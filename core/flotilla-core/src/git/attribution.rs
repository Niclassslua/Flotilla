//! Commit attribution, ported from the Mac (`GitKit.CommitAttributionHooks`,
//! `CommitAttributionPayload` and the app's `CommitAttributionService`). The files on disk are
//! the same format, so the Mac app and Rune read each other's payloads, spools and markers.
//!
//! - **Launch**: [`environment`] writes the session's payload and returns the environment that
//!   points the agent's git (and only its git) at Flotilla's hooks directory.
//! - **Local**: the hooks spool events into the payload; [`ingest`] stores them.
//! - **Shared**: the hooks commit markers under `.flotilla/sessions/`; [`attributions`] prefers
//!   them over local records.

use std::{
    collections::{HashMap, HashSet},
    fs,
    io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    domain::AgentKind,
    git::commands::Git,
    settings::{CoreAppSettings, CoreCommitAttributionMode},
    store::{
        records::parse_agent, CoreAttributedCommitLinkRecord, CoreAttributedCommitRecord,
        CoreAttributionSessionRecord, CoreSessionRecord, CoreSessionStore,
    },
};

pub const HOOKS_VERSION: &str = "v4";
const MARKER: &str = "# flotilla-agent-hooks v4";
const SHARED: &str = ".flotilla/sessions";
const FORWARDED_HOOKS: [&str; 12] = [
    "applypatch-msg", "commit-msg", "post-applypatch", "post-checkout",
    "post-merge", "pre-applypatch", "pre-auto-gc", "pre-merge-commit",
    "pre-push", "pre-rebase", "post-index-change", "prepare-commit-msg",
];
/// A rewritten commit is committed after the original was recorded; the slack only absorbs
/// clock differences between git and the hook.
const REWRITE_SEARCH_SLACK_SECS: i64 = 24 * 60 * 60;

const PRE: &str = r####"#!/bin/sh
{MARKER}
# Runs the repository's own pre-commit first, so a failing check still
# aborts the commit before anything is staged. In Shared mode it then
# swaps this session's attribution marker into the commit.

{RESOLVE}
if [ -n "$flotilla_original" ] && [ -x "$flotilla_original/pre-commit" ]; then
  "$flotilla_original/pre-commit" "$@" || exit $?
fi

{MODE}[ "$flotilla_mode" = shared ] || exit 0

# A merge is attributed through the commits it brings in.
flotilla_merge_head=$(git rev-parse --git-path MERGE_HEAD 2>/dev/null)
[ -n "$flotilla_merge_head" ] && [ -f "$flotilla_merge_head" ] && exit 0

flotilla_git_dir=$(git rev-parse --absolute-git-dir 2>/dev/null) || exit 0
for flotilla_state in rebase-merge rebase-apply CHERRY_PICK_HEAD REVERT_HEAD; do
  [ -e "$flotilla_git_dir/$flotilla_state" ] && exit 0
done

{STAMP}
flotilla_stamp >/dev/null 2>&1
exit 0

"####;

const POST: &str = r####"#!/bin/sh
{MARKER}
# Runs the repository's own post-commit, reconciles shared marker paths,
# and publishes a complete local event when Local mode is active.

{RESOLVE}
if [ -n "$flotilla_original" ] && [ -x "$flotilla_original/post-commit" ]; then
  "$flotilla_original/post-commit" "$@"
fi

{MODE}case "$flotilla_mode" in
  shared|local) ;;
  *) exit 0 ;;
esac
[ -n "$flotilla_session" ] && [ -n "$flotilla_dir" ] || exit 0

# Rebases, cherry-picks and reverts replay commits that already carry
# their own attribution, or none that belongs to this session.
flotilla_git_dir=$(git rev-parse --absolute-git-dir 2>/dev/null) || exit 0
for flotilla_state in rebase-merge rebase-apply CHERRY_PICK_HEAD REVERT_HEAD; do
  [ -e "$flotilla_git_dir/$flotilla_state" ] && exit 0
done
git rev-parse -q --verify HEAD^2 >/dev/null 2>&1 && exit 0

if [ "$flotilla_mode" = shared ]; then
  flotilla_rel="{SHARED}/$flotilla_session"
  if git diff-tree --root --no-commit-id --no-renames --name-only -r --diff-filter=A HEAD -- "$flotilla_rel" | grep -q '/m-'; then
    # `git commit <path>` commits from a temporary index. Bring the real
    # index in line, or the next commit would delete the new marker.
    git reset -q HEAD -- "$flotilla_rel" >/dev/null 2>&1
    exit 0
  fi

  # Never amend a completed commit: doing so changes its identity and
  # can include unrelated staged changes. --no-verify opts out.
  exit 0
fi

flotilla_json() {
  printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g'
}
flotilla_sha=$(git rev-parse HEAD 2>/dev/null) || exit 0
flotilla_email=$(git log -1 --format=%ae HEAD 2>/dev/null)
flotilla_time=$(git log -1 --format=%at HEAD 2>/dev/null)
flotilla_common=$(cd "$(git rev-parse --git-common-dir 2>/dev/null)" 2>/dev/null && pwd -P) || exit 0
flotilla_event=$(mktemp "$flotilla_dir/event-pending-XXXXXXXX") || exit 0
printf '{"event":"commit","sha":"%s","authorEmail":"%s","authorTime":%s,"commonDirectory":"%s","agent":"%s","model":"%s","session":%s,"recordedAt":%s}\n' \
  "$flotilla_sha" \
  "$(flotilla_json "$flotilla_email")" \
  "${flotilla_time:-0}" \
  "$(flotilla_json "$flotilla_common")" \
  "$(flotilla_json "$(cat "$flotilla_dir/agent" 2>/dev/null)")" \
  "$(flotilla_json "$(cat "$flotilla_dir/model" 2>/dev/null)")" \
  "$(cat "$flotilla_dir/session.json" 2>/dev/null || printf null)" \
  "$(date +%s)" > "$flotilla_event"
mv "$flotilla_event" "$flotilla_event.ready"
exit 0

"####;

const REWRITE: &str = r####"#!/bin/sh
{MARKER}
# Runs the repository's own post-rewrite with the same input. In Local mode
# it then records git's old -> new commit mapping for amend and rebase.

{RESOLVE}
flotilla_input=$(cat)
if [ -n "$flotilla_original" ] && [ -x "$flotilla_original/post-rewrite" ]; then
  printf '%s\n' "$flotilla_input" | "$flotilla_original/post-rewrite" "$@"
fi

{MODE}[ "$flotilla_mode" = local ] && [ -n "$flotilla_dir" ] || exit 0

flotilla_pairs=$(printf '%s\n' "$flotilla_input" | awk 'NF >= 2 { printf "%s[\"%s\",\"%s\"]", (n++ ? "," : ""), $1, $2 }')
[ -n "$flotilla_pairs" ] || exit 0
flotilla_common=$(cd "$(git rev-parse --git-common-dir 2>/dev/null)" 2>/dev/null && pwd -P) || exit 0
flotilla_common=$(printf '%s' "$flotilla_common" | sed 's/\\/\\\\/g; s/"/\\"/g')
flotilla_event=$(mktemp "$flotilla_dir/event-pending-XXXXXXXX") || exit 0
printf '{"event":"rewrite","kind":"%s","commonDirectory":"%s","pairs":[%s],"recordedAt":%s}\n' "${1:-unknown}" "$flotilla_common" "$flotilla_pairs" "$(date +%s)" > "$flotilla_event"
mv "$flotilla_event" "$flotilla_event.ready"
exit 0

"####;

const FORWARD: &str = r####"#!/bin/sh
{MARKER}
# Forwards to the hook this repository would have run.

{RESOLVE}
[ -n "$flotilla_original" ] || exit 0
[ -x "$flotilla_original/{HOOK}" ] || exit 0
exec "$flotilla_original/{HOOK}" "$@"

"####;

const RESOLVE: &str = r####"# Remove our appended override while retaining prior environment config.
# Nested Flotilla launches inherit the original base count.
if [ -n "$FLOTILLA_ORIGINAL_HOOKS" ]; then
  flotilla_original="$FLOTILLA_ORIGINAL_HOOKS"
else
  flotilla_original=$(GIT_CONFIG_COUNT="${FLOTILLA_BASE_GIT_CONFIG_COUNT:-0}" git config --get core.hooksPath 2>/dev/null)
  if [ -z "$flotilla_original" ]; then
    flotilla_original=$(GIT_CONFIG_COUNT="${FLOTILLA_BASE_GIT_CONFIG_COUNT:-0}" git rev-parse --git-path hooks 2>/dev/null)
  fi
fi
"####;

const MODE: &str = r####"flotilla_dir="${FLOTILLA_ATTRIBUTION_DIR:-}"
flotilla_session="${FLOTILLA_SESSION:-}"
flotilla_mode=off
if [ -n "$flotilla_dir" ] && [ -r "$flotilla_dir/mode" ]; then
  flotilla_mode=$(tr -d '[:space:]' < "$flotilla_dir/mode")
fi
"####;

const STAMP: &str = r####"flotilla_slug() {
  printf '%s' "$1" | tr -c 'A-Za-z0-9._-' '-' | cut -c1-64
}

flotilla_stamp() {
  [ -n "$flotilla_session" ] && [ -n "$flotilla_dir" ] || return 1
  flotilla_top=$(git rev-parse --show-toplevel 2>/dev/null) || return 1
  flotilla_rel="{SHARED}/$flotilla_session"
  mkdir -p "$flotilla_top/$flotilla_rel" || return 1
  if [ -r "$flotilla_dir/prompt.md" ] && ! git ls-files --error-unmatch -- "$flotilla_rel/prompt.md" >/dev/null 2>&1; then
    cp "$flotilla_dir/prompt.md" "$flotilla_top/$flotilla_rel/prompt.md" || return 1
    git add -- "$flotilla_top/$flotilla_rel/prompt.md" || return 1
  fi
  for flotilla_old in $(git ls-files -- "$flotilla_rel/m-*"); do
    git rm -q --cached -- "$flotilla_old" >/dev/null 2>&1
    rm -f "$flotilla_top/$flotilla_old"
  done
  flotilla_agent=$(flotilla_slug "$(cat "$flotilla_dir/agent" 2>/dev/null)")
  flotilla_model=$(flotilla_slug "$(cat "$flotilla_dir/model" 2>/dev/null)")
  flotilla_marker="$flotilla_rel/m-$(od -An -N6 -tx1 /dev/urandom | tr -d ' \n').${flotilla_agent:-unknown}.${flotilla_model:-default}"
  : > "$flotilla_top/$flotilla_marker" || return 1
  git add -- "$flotilla_top/$flotilla_marker"
}
"####;
fn script(template: &str, hook: &str) -> String {
    template
        .replace("{RESOLVE}", RESOLVE)
        .replace("{MODE}", MODE)
        .replace("{STAMP}", STAMP)
        .replace("{MARKER}", MARKER)
        .replace("{SHARED}", SHARED)
        .replace("{HOOK}", hook)
}

pub fn hooks_directory(support_dir: &Path) -> PathBuf {
    support_dir.join(format!("attribution-hooks-{HOOKS_VERSION}"))
}

pub fn payload_root(support_dir: &Path) -> PathBuf {
    support_dir.join("attribution")
}

pub fn payload_directory(support_dir: &Path, session_id: &str) -> PathBuf {
    payload_root(support_dir).join(session_id)
}

/// Writes the hooks directory. Idempotent.
pub fn prepare_hooks(directory: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(directory)?;
    let mut scripts = vec![
        ("pre-commit", script(PRE, "")),
        ("post-commit", script(POST, "")),
        ("post-rewrite", script(REWRITE, "")),
    ];
    scripts.extend(FORWARDED_HOOKS.iter().map(|hook| (*hook, script(FORWARD, hook))));
    for (name, contents) in scripts {
        let path = directory.join(name);
        write_atomic(&path, contents.as_bytes())?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temp = path.with_extension(format!("tmp-{}", uuid::Uuid::new_v4()));
    fs::write(&temp, bytes)?;
    fs::rename(&temp, path)
}

/// The project's override, else the default (Mac `commitAttributionMode(forProject:)`).
pub fn mode_for(settings: &CoreAppSettings, project_id: Option<&str>) -> CoreCommitAttributionMode {
    project_id
        .and_then(|id| {
            settings
                .git
                .project_commit_attribution
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(id))
                .map(|(_, mode)| mode.clone())
        })
        .unwrap_or_else(|| settings.git.default_commit_attribution.clone())
}

fn mode_name(mode: &CoreCommitAttributionMode) -> &'static str {
    match mode {
        CoreCommitAttributionMode::Off => "off",
        CoreCommitAttributionMode::Local => "local",
        CoreCommitAttributionMode::Shared => "shared",
    }
}

/// `CommitAttributionSessionInfo`, encoded as the Mac's `JSONEncoder` does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    #[serde(rename = "sessionID")]
    pub session_id: String,
    #[serde(rename = "projectID", default)]
    pub project_id: Option<String>,
    pub agent: String,
    #[serde(default)]
    pub model: Option<String>,
    pub title: String,
    pub prompt: String,
    /// ISO 8601 without fractional seconds: Foundation's `.iso8601` rejects them.
    pub created_at: String,
}

impl SessionInfo {
    pub fn from_session(session: &CoreSessionRecord) -> Self {
        Self {
            session_id: session.id.to_uppercase(),
            // Swift decodes this as a UUID; anything else would make the whole payload unreadable.
            project_id: session
                .project_id
                .clone()
                .filter(|id| uuid::Uuid::parse_str(id).is_ok())
                .map(|id| id.to_uppercase()),
            agent: session.agent.case_name().into(),
            model: session.model.clone().filter(|model| !model.is_empty()),
            title: session.title.clone(),
            prompt: session.goal.clone(),
            created_at: iso8601(session.created_at_unix_ms.div_euclid(1000)),
        }
    }

    fn created_at_unix_ms(&self) -> i64 {
        crate::transcript::parse_iso8601(&self.created_at)
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |duration| duration.as_millis() as i64)
    }
}

fn iso8601(unix_secs: i64) -> String {
    let full = crate::transcript::format_iso8601(UNIX_EPOCH + Duration::from_secs(unix_secs.max(0) as u64));
    // "…T12:34:56.000Z" -> "…T12:34:56Z"
    format!("{}Z", &full[..full.len() - 5])
}

/// `prompt.md`: front matter a reviewer can read in a pull request, then the prompt.
pub fn render_prompt_document(info: &SessionInfo) -> String {
    let title = serde_json::to_string(&info.title).unwrap_or_else(|_| "\"\"".into());
    format!(
        "---\nsession: {}\nagent: {}\nmodel: {}\ncreated: {}\ntitle: {title}\n---\n\n{}\n",
        info.session_id,
        info.agent,
        info.model.as_deref().unwrap_or("default"),
        info.created_at,
        info.prompt
    )
}

pub fn parse_prompt_document(text: &str) -> Option<SessionInfo> {
    let body = text.strip_prefix("---\n")?;
    let end = body.find("\n---\n")?;
    let fields: HashMap<&str, &str> = body[..end]
        .lines()
        .filter_map(|line| line.split_once(':').map(|(key, value)| (key, value.trim())))
        .collect();
    let session_id = fields.get("session").filter(|id| uuid::Uuid::parse_str(id).is_ok())?;
    let agent = fields.get("agent").filter(|agent| !agent.is_empty())?;
    let mut prompt = &body[end + 5..];
    prompt = prompt.strip_prefix('\n').unwrap_or(prompt);
    prompt = prompt.strip_suffix('\n').unwrap_or(prompt);
    Some(SessionInfo {
        session_id: session_id.to_string(),
        project_id: None,
        agent: agent.to_string(),
        model: fields.get("model").filter(|m| !m.is_empty() && **m != "default").map(|m| m.to_string()),
        title: fields.get("title").and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default(),
        prompt: prompt.into(),
        created_at: fields.get("created").map(|c| c.to_string()).unwrap_or_default(),
    })
}

/// Writes everything the hooks read, each file atomically. The mode goes off first and is
/// set last, so a hook never sees a mode without the files it needs.
pub fn write_payload(info: &SessionInfo, mode: &CoreCommitAttributionMode, directory: &Path) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    write_atomic(&directory.join("mode"), b"off")?;
    if matches!(mode, CoreCommitAttributionMode::Off) {
        return Ok(());
    }
    write_atomic(&directory.join("agent"), info.agent.as_bytes())?;
    write_atomic(&directory.join("model"), info.model.as_deref().unwrap_or("default").as_bytes())?;
    write_atomic(&directory.join("prompt.md"), render_prompt_document(info).as_bytes())?;
    write_atomic(&directory.join("session.json"), &serde_json::to_vec(info).map_err(io::Error::other)?)?;
    write_atomic(&directory.join("mode"), mode_name(mode).as_bytes())
}

/// The environment for an agent (or Flotilla's own commit) in `session`: `base` plus the
/// hooks override. `None` when preparing fails: attribution must never be the reason a
/// session doesn't start or a commit doesn't happen.
pub fn environment(
    support_dir: &Path,
    settings: &CoreAppSettings,
    session: &CoreSessionRecord,
    base: &HashMap<String, String>,
) -> Option<HashMap<String, String>> {
    let hooks = hooks_directory(support_dir);
    let payload = payload_directory(support_dir, &session.id);
    let mode = mode_for(settings, session.project_id.as_deref());
    prepare_hooks(&hooks).ok()?;
    write_payload(&SessionInfo::from_session(session), &mode, &payload).ok()?;
    let mut env = base.clone();
    let count: usize = base.get("GIT_CONFIG_COUNT").and_then(|c| c.parse().ok()).unwrap_or(0);
    env.insert(format!("GIT_CONFIG_KEY_{count}"), "core.hooksPath".into());
    env.insert(format!("GIT_CONFIG_VALUE_{count}"), hooks.to_string_lossy().into_owned());
    env.insert("GIT_CONFIG_COUNT".into(), (count + 1).to_string());
    env.entry("FLOTILLA_BASE_GIT_CONFIG_COUNT".into()).or_insert_with(|| count.to_string());
    env.insert("FLOTILLA_ATTRIBUTION_DIR".into(), payload.to_string_lossy().into_owned());
    env.insert("FLOTILLA_SESSION".into(), session.id.clone());
    // Set even when empty: one inherited from an outer agent session would point the
    // scripts at that session's hooks.
    env.insert("FLOTILLA_ORIGINAL_HOOKS".into(), String::new());
    Some(env)
}

/// Rewrites the payload of every session that has one, so a changed mode reaches agents
/// that are already running.
pub fn refresh_payloads(support_dir: &Path, settings: &CoreAppSettings, sessions: &[CoreSessionRecord]) {
    for session in sessions {
        let directory = payload_directory(support_dir, &session.id);
        if directory.exists() {
            let mode = mode_for(settings, session.project_id.as_deref());
            let _ = write_payload(&SessionInfo::from_session(session), &mode, &directory);
        }
    }
}

// MARK: - Events

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Commit {
        sha: String,
        author_email: String,
        author_time: i64,
        common_directory: String,
        agent: String,
        model: Option<String>,
        session: Option<SessionInfo>,
        recorded_at: i64,
    },
    Rewrite {
        common_directory: String,
        pairs: Vec<(String, String)>,
        recorded_at: i64,
    },
}

impl Event {
    pub fn parse(line: &str) -> Option<Self> {
        let object: serde_json::Map<String, Value> = serde_json::from_str(line).ok()?;
        let text = |key: &str| object.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
        let number = |key: &str| object.get(key).and_then(Value::as_f64).unwrap_or(0.0) as i64;
        let common_directory = text("commonDirectory");
        if common_directory.is_empty() {
            return None;
        }
        match object.get("event")?.as_str()? {
            "commit" => Some(Self::Commit {
                sha: Some(text("sha")).filter(|sha| !sha.is_empty())?,
                author_email: text("authorEmail"),
                author_time: number("authorTime"),
                common_directory,
                agent: text("agent"),
                model: Some(text("model")).filter(|m| !m.is_empty() && m != "default"),
                session: object.get("session").and_then(|s| serde_json::from_value(s.clone()).ok()),
                recorded_at: number("recordedAt"),
            }),
            "rewrite" => {
                let pairs: Vec<(String, String)> = object
                    .get("pairs")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|pair| {
                        let pair = pair.as_array()?;
                        Some((pair.first()?.as_str()?.to_owned(), pair.get(1)?.as_str()?.to_owned()))
                    })
                    .collect();
                (!pairs.is_empty()).then(|| Self::Rewrite { common_directory, pairs, recorded_at: number("recordedAt") })
            }
            _ => None,
        }
    }

    fn order(&self) -> (i64, u8) {
        match self {
            Self::Commit { recorded_at, .. } => (*recorded_at, 0),
            Self::Rewrite { recorded_at, .. } => (*recorded_at, 1),
        }
    }
}

/// The published event files in a payload, oldest first, and their events in order.
fn claim_events(directory: &Path) -> (Vec<Event>, Vec<PathBuf>) {
    let mut files: Vec<(SystemTime, PathBuf)> = fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| matches!(path.extension().and_then(|e| e.to_str()), Some("ready" | "claimed")))
        .map(|path| (fs::metadata(&path).and_then(|m| m.modified()).unwrap_or(UNIX_EPOCH), path))
        .collect();
    files.sort();
    let mut events: Vec<Event> = files
        .iter()
        .filter_map(|(_, path)| fs::read_to_string(path).ok())
        .flat_map(|text| text.lines().filter_map(Event::parse).collect::<Vec<_>>())
        .collect();
    events.sort_by_key(Event::order);
    (events, files.into_iter().map(|(_, path)| path).collect())
}

// MARK: - Ingesting

/// Stores what the hooks spooled for every session, including deleted ones: their payload
/// still says who they were. Spool files are deleted only once stored.
pub fn ingest(store: &CoreSessionStore, git: &Git, support_dir: &Path) {
    for entry in fs::read_dir(payload_root(support_dir)).into_iter().flatten().flatten() {
        let directory = entry.path();
        let Some(info) = fs::read(directory.join("session.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<SessionInfo>(&bytes).ok())
        else {
            continue;
        };
        let Some(agent) = parse_agent(&info.agent) else { continue };
        let (events, files) = claim_events(&directory);
        if events.is_empty() && files.is_empty() {
            continue;
        }
        if store_events(store, git, &events, &info, agent).is_ok() {
            for file in files {
                let _ = fs::remove_file(file);
            }
        }
    }
}

fn store_events(
    store: &CoreSessionStore,
    git: &Git,
    events: &[Event],
    fallback: &SessionInfo,
    session_agent: AgentKind,
) -> Result<(), crate::store::StoreError> {
    let mut snapshotted: HashSet<(String, String)> = HashSet::new();
    for event in events {
        match event {
            Event::Commit { sha, author_email, author_time, common_directory, agent, model, session, recorded_at } => {
                let info = session.as_ref().unwrap_or(fallback);
                let key = (info.session_id.clone(), common_directory.clone());
                if snapshotted.insert(key.clone())
                    && !store
                        .load_attribution_sessions(common_directory.clone())?
                        .iter()
                        .any(|s| s.session_id.eq_ignore_ascii_case(&info.session_id))
                {
                    store.save_attribution_session(CoreAttributionSessionRecord {
                        session_id: info.session_id.clone(),
                        project_id: info.project_id.clone(),
                        repository_key: common_directory.clone(),
                        agent: session_agent,
                        model: info.model.clone(),
                        title: info.title.clone(),
                        prompt: info.prompt.clone(),
                        combined_patch_id: None,
                        created_at_unix_ms: info.created_at_unix_ms(),
                    })?;
                }
                if store
                    .load_attributed_commits(common_directory.clone())?
                    .iter()
                    .any(|c| c.session_id.eq_ignore_ascii_case(&info.session_id) && &c.original_sha == sha)
                {
                    continue;
                }
                let id = uuid::Uuid::new_v4().to_string().to_uppercase();
                store.save_attributed_commits(
                    vec![CoreAttributedCommitRecord {
                        id: id.clone(),
                        session_id: info.session_id.clone(),
                        repository_key: common_directory.clone(),
                        author_email: author_email.clone(),
                        author_time: *author_time,
                        patch_id: git.patch_id_of_commit(sha.clone(), common_directory.clone()).ok().flatten(),
                        original_sha: sha.clone(),
                        agent: parse_agent(agent).unwrap_or(session_agent),
                        model: model.clone(),
                        recorded_at_unix_ms: recorded_at * 1000,
                    }],
                    vec![CoreAttributedCommitLinkRecord {
                        commit_id: id,
                        sha: sha.clone(),
                        source: "recorded".into(),
                        verified_at_unix_ms: recorded_at * 1000,
                    }],
                )?;
            }
            Event::Rewrite { common_directory, pairs, recorded_at } => {
                let links = store.load_attributed_commit_links(common_directory.clone())?;
                let moved = pairs
                    .iter()
                    .flat_map(|(old, new)| {
                        links.iter().filter(move |link| &link.sha == old).map(move |link| CoreAttributedCommitLinkRecord {
                            commit_id: link.commit_id.clone(),
                            sha: new.clone(),
                            source: "rewrite".into(),
                            verified_at_unix_ms: recorded_at * 1000,
                        })
                    })
                    .collect();
                store.save_attributed_commit_links(moved)?;
            }
        }
    }
    Ok(())
}

/// Removes every record kept on this computer, including events not yet ingested, which
/// would otherwise bring them back.
pub fn delete_local_records(store: &CoreSessionStore, support_dir: &Path) -> Result<(), crate::store::StoreError> {
    for entry in fs::read_dir(payload_root(support_dir)).into_iter().flatten().flatten() {
        for file in claim_events(&entry.path()).1 {
            let _ = fs::remove_file(file);
        }
    }
    store.delete_all_commit_attribution()
}

// MARK: - Resolving

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Recorded by this computer's hooks.
    ThisComputer,
    /// A marker committed into the repository.
    Repository,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CommitAttribution {
    pub agent: AgentKind,
    pub model: Option<String>,
    pub session_id: String,
    pub session_title: Option<String>,
    pub prompt: Option<String>,
    pub source: Source,
}

/// Which agent session made each of `shas`. Markers in the repository outrank local records.
pub fn attributions(
    store: &CoreSessionStore,
    git: &Git,
    support_dir: &Path,
    shas: &[String],
    repo_path: &str,
    sessions: &[CoreSessionRecord],
) -> HashMap<String, CommitAttribution> {
    if shas.is_empty() {
        return HashMap::new();
    }
    let mut result = recorded(store, git, support_dir, shas, repo_path, sessions);
    result.extend(shared(git, shas, repo_path, sessions));
    result
}

fn live<'a>(sessions: &'a [CoreSessionRecord], id: &str) -> Option<&'a CoreSessionRecord> {
    sessions.iter().find(|session| session.id.eq_ignore_ascii_case(id))
}

fn recorded(
    store: &CoreSessionStore,
    git: &Git,
    support_dir: &Path,
    shas: &[String],
    repo_path: &str,
    sessions: &[CoreSessionRecord],
) -> HashMap<String, CommitAttribution> {
    // Resolved before ingesting, so a path that isn't a repository never drains the spool.
    let Some(key) = git.common_git_directory(repo_path.into()).ok().flatten() else {
        return HashMap::new();
    };
    ingest(store, git, support_dir);
    let (Ok(snapshots), Ok(commits), Ok(mut links)) = (
        store.load_attribution_sessions(key.clone()),
        store.load_attributed_commits(key.clone()),
        store.load_attributed_commit_links(key.clone()),
    ) else {
        return HashMap::new();
    };
    if snapshots.is_empty() {
        return HashMap::new();
    }
    links.extend(repair_links(store, git, &commits, &links, repo_path));

    let requested: HashSet<&String> = shas.iter().collect();
    let commits_by_id: HashMap<&str, &CoreAttributedCommitRecord> =
        commits.iter().map(|commit| (commit.id.as_str(), commit)).collect();
    let mut chosen: HashMap<String, &CoreAttributedCommitRecord> = HashMap::new();
    for link in links.iter().filter(|link| requested.contains(&link.sha)) {
        let Some(commit) = commits_by_id.get(link.commit_id.as_str()) else { continue };
        // A squash can absorb several recorded commits; the newest speaks for it.
        if chosen.get(&link.sha).is_some_and(|current| current.author_time >= commit.author_time) {
            continue;
        }
        chosen.insert(link.sha.clone(), commit);
    }
    chosen
        .into_iter()
        .filter_map(|(sha, commit)| {
            let snapshot = snapshots.iter().find(|s| s.session_id.eq_ignore_ascii_case(&commit.session_id))?;
            Some((
                sha,
                CommitAttribution {
                    agent: commit.agent,
                    model: commit.model.clone(),
                    session_id: commit.session_id.clone(),
                    session_title: Some(live(sessions, &commit.session_id).map_or(&snapshot.title, |s| &s.title).clone()),
                    prompt: Some(snapshot.prompt.clone()),
                    source: Source::ThisComputer,
                },
            ))
        })
        .collect()
}

/// Finds where recorded commits live after git rewrote them outside the agent (a terminal
/// rebase, a squash merge): only a unique candidate with the same author and patch counts.
fn repair_links(
    store: &CoreSessionStore,
    git: &Git,
    commits: &[CoreAttributedCommitRecord],
    links: &[CoreAttributedCommitLinkRecord],
    repo_path: &str,
) -> Vec<CoreAttributedCommitLinkRecord> {
    let Some(oldest) = commits.iter().map(|c| c.recorded_at_unix_ms / 1000).min() else { return Vec::new() };
    let Ok(identities) = git.commit_identities(repo_path.into(), oldest - REWRITE_SEARCH_SLACK_SECS) else {
        return Vec::new();
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let mut repaired = Vec::new();
    for commit in commits {
        let known: HashSet<&str> =
            links.iter().filter(|l| l.commit_id == commit.id).map(|l| l.sha.as_str()).collect();
        // Identical patches from separate recorded contributions can't be told apart.
        let twins = commits
            .iter()
            .filter(|c| c.author_email == commit.author_email && c.author_time == commit.author_time && c.patch_id == commit.patch_id)
            .count();
        let Some(patch) = commit.patch_id.as_ref().filter(|_| twins == 1) else { continue };
        // ponytail: one `git patch-id` per candidate per lookup; cache by SHA if History gets slow.
        let matches: Vec<&str> = identities
            .iter()
            .filter(|id| id.author_email == commit.author_email && id.author_time == commit.author_time)
            .filter(|id| !known.contains(id.sha.as_str()))
            .filter(|id| git.patch_id_of_commit(id.sha.clone(), repo_path.into()).ok().flatten().as_ref() == Some(patch))
            .map(|id| id.sha.as_str())
            .collect();
        if let [sha] = matches[..] {
            repaired.push(CoreAttributedCommitLinkRecord {
                commit_id: commit.id.clone(),
                sha: sha.into(),
                source: "authorTime".into(),
                verified_at_unix_ms: now,
            });
        }
    }
    let _ = store.save_attributed_commit_links(repaired.clone());
    repaired
}

/// `.flotilla/sessions/<session>/m-<id>.<agent>.<model>` → (session, agent, model slug).
pub fn parse_marker(path: &str) -> Option<(String, String, String)> {
    let parts: Vec<&str> = path.split('/').collect();
    let [dot, sessions, session, file] = parts[..] else { return None };
    if format!("{dot}/{sessions}") != SHARED || uuid::Uuid::parse_str(session).is_err() {
        return None;
    }
    let mut fields = file.strip_prefix("m-")?.splitn(3, '.');
    let (id, agent, model) = (fields.next()?, fields.next()?, fields.next()?);
    (!id.is_empty() && !agent.is_empty() && !model.is_empty())
        .then(|| (session.to_owned(), agent.to_owned(), model.to_owned()))
}

/// The hooks' file-name spelling of a value.
pub fn slug(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '-' })
        .take(64)
        .collect()
}

fn shared(git: &Git, shas: &[String], repo_path: &str, sessions: &[CoreSessionRecord]) -> HashMap<String, CommitAttribution> {
    let Ok(entries) = git.added_attribution_markers(shas.to_vec(), repo_path.into()) else { return HashMap::new() };
    entries
        .into_iter()
        .filter_map(|entry| {
            let (session_id, agent, model_slug) = entry.markers.iter().find_map(|path| parse_marker(path))?;
            let agent = parse_agent(&agent)?;
            let document = git
                .file_contents(repo_path.into(), format!("{SHARED}/{session_id}/prompt.md"), entry.sha.clone())
                .ok()
                .flatten()
                .and_then(|text| parse_prompt_document(&text));
            let live = live(sessions, &session_id);
            // The marker spells the model as a slug; the document has the exact name.
            let model = match document.as_ref().and_then(|d| d.model.clone()) {
                Some(exact) if slug(&exact) == model_slug => Some(exact),
                _ => (model_slug != "default").then_some(model_slug),
            };
            Some((
                entry.sha,
                CommitAttribution {
                    agent,
                    model,
                    session_title: live.map(|s| s.title.clone()).or_else(|| document.as_ref().map(|d| d.title.clone())),
                    prompt: document.map(|d| d.prompt).or_else(|| live.map(|s| s.goal.clone())),
                    session_id,
                    source: Source::Repository,
                },
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::SessionMode;
    use std::process::Command;

    fn session(id: &str, project: Option<&str>) -> CoreSessionRecord {
        CoreSessionRecord {
            share: None,
            shared_from: None,
            share_prompt_dismissed_pr: None,
            id: id.into(),
            title: "Fix \"retry\" logic".into(),
            goal: "Make retries back off.".into(),
            agent: AgentKind::CodexCli,
            model: Some("gpt-6.2-sol".into()),
            effort: None,
            project_id: project.map(Into::into),
            working_directory: String::new(),
            worktree: None,
            status: None,
            waiting_reason: None,
            status_changed_at_unix_ms: None,
            kanban_column_id: None,
            workflow_stage: None,
            starting_mode: SessionMode::Act,
            agent_session_id: None,
            native_transcript_path: None,
            pending_handoff: None,
            linked_issue: None,
            terminal_scrollback: Vec::new(),
            created_at_unix_ms: 1_765_000_000_123,
            last_active_at_unix_ms: 0,
            is_unreadable: false,
            unreadable_reason: None,
        }
    }

    fn git(repo: &Path, env: &HashMap<String, String>, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(repo)
            .envs(env)
            .env("GIT_AUTHOR_NAME", "T")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "T")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    fn setup(mode: CoreCommitAttributionMode) -> (PathBuf, PathBuf, CoreAppSettings, CoreSessionRecord) {
        let root = std::env::temp_dir().join(format!("flotilla-attribution-{}", uuid::Uuid::new_v4()));
        let (repo, support) = (root.join("repo"), root.join("support"));
        fs::create_dir_all(&repo).unwrap();
        git(&repo, &HashMap::new(), &["init", "-q"]);
        let mut settings = CoreAppSettings::default_with_worktree_dir("");
        let project = "6F1C2B3A-0000-4000-8000-00000000000A";
        settings.git.default_commit_attribution = CoreCommitAttributionMode::Off;
        settings.git.project_commit_attribution.insert(project.into(), mode);
        (repo, support, settings, session(&uuid::Uuid::new_v4().to_string().to_uppercase(), Some(project)))
    }

    #[test]
    fn local_mode_records_commits_and_follows_amends() {
        let (repo, support, settings, session) = setup(CoreCommitAttributionMode::Local);
        let env = environment(&support, &settings, &session, &HashMap::new()).unwrap();
        fs::write(repo.join("a.txt"), "one\n").unwrap();
        git(&repo, &env, &["add", "a.txt"]);
        git(&repo, &env, &["commit", "-qm", "first"]);
        git(&repo, &env, &["commit", "-q", "--amend", "-m", "first, amended"]);
        let head = git(&repo, &HashMap::new(), &["rev-parse", "HEAD"]);

        let store = CoreSessionStore::open_memory().unwrap();
        let found = attributions(&store, &Git::new(None, HashMap::new()), &support, &[head.clone()], repo.to_str().unwrap(), &[]);
        let attribution = found.get(&head).expect("the amended commit is attributed");
        assert_eq!(attribution.agent, AgentKind::CodexCli);
        assert_eq!(attribution.model.as_deref(), Some("gpt-6.2-sol"));
        assert_eq!(attribution.session_title.as_deref(), Some("Fix \"retry\" logic"));
        assert_eq!(attribution.source, Source::ThisComputer);
        let leftover = fs::read_dir(payload_directory(&support, &session.id)).unwrap().flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "ready")).count();
        assert_eq!(leftover, 0, "ingested spool files are deleted");
        // Nothing entered the repository.
        assert!(!repo.join(".flotilla").exists());
    }

    #[test]
    fn shared_mode_commits_a_marker_and_prompt() {
        let (repo, support, settings, session) = setup(CoreCommitAttributionMode::Shared);
        let env = environment(&support, &settings, &session, &HashMap::new()).unwrap();
        fs::write(repo.join("a.txt"), "one\n").unwrap();
        git(&repo, &env, &["add", "a.txt"]);
        git(&repo, &env, &["commit", "-qm", "first"]);
        let head = git(&repo, &HashMap::new(), &["rev-parse", "HEAD"]);

        let store = CoreSessionStore::open_memory().unwrap();
        let found = attributions(&store, &Git::new(None, HashMap::new()), &support, &[head.clone()], repo.to_str().unwrap(), &[]);
        let attribution = found.get(&head).expect("the marker attributes the commit");
        assert_eq!((attribution.agent, attribution.source), (AgentKind::CodexCli, Source::Repository));
        assert_eq!(attribution.model.as_deref(), Some("gpt-6.2-sol"));
        assert_eq!(attribution.prompt.as_deref(), Some("Make retries back off."));
    }

    #[test]
    fn off_mode_and_plain_git_record_nothing() {
        let (repo, support, mut settings, session) = setup(CoreCommitAttributionMode::Off);
        settings.git.project_commit_attribution.clear();
        let env = environment(&support, &settings, &session, &HashMap::new()).unwrap();
        fs::write(repo.join("a.txt"), "one\n").unwrap();
        git(&repo, &env, &["add", "a.txt"]);
        git(&repo, &env, &["commit", "-qm", "first"]);
        let head = git(&repo, &HashMap::new(), &["rev-parse", "HEAD"]);
        let store = CoreSessionStore::open_memory().unwrap();
        assert!(attributions(&store, &Git::new(None, HashMap::new()), &support, &[head], repo.to_str().unwrap(), &[]).is_empty());
    }

    #[test]
    fn payload_and_prompt_round_trip_in_the_mac_format() {
        let info = SessionInfo::from_session(&session("6f1c2b3a-0000-4000-8000-0000000000aa", Some("not-a-uuid")));
        assert_eq!(info.created_at, "2025-12-06T05:46:40Z");
        assert_eq!(info.project_id, None, "Swift decodes projectID as a UUID");
        let json: Value = serde_json::to_value(&info).unwrap();
        assert!(json.get("sessionID").is_some() && json.get("createdAt").is_some());
        let parsed = parse_prompt_document(&render_prompt_document(&info)).unwrap();
        assert_eq!((parsed.title, parsed.prompt, parsed.model), (info.title, info.prompt, info.model));
        assert_eq!(
            parse_marker(".flotilla/sessions/6F1C2B3A-0000-4000-8000-0000000000AA/m-0a1b.codexCLI.gpt-6.2-sol"),
            Some(("6F1C2B3A-0000-4000-8000-0000000000AA".into(), "codexCLI".into(), "gpt-6.2-sol".into()))
        );
        assert_eq!(slug("anthropic/claude opus"), "anthropic-claude-opus");
    }
}
