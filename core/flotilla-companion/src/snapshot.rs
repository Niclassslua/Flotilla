//! Translates session records into what the phone renders; twin of
//! `CompanionSnapshotBuilder` and `FleetDelta`.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use base64::{Engine, engine::general_purpose::STANDARD};
use flotilla_core::agents::fetch::{fetch_model_families, fetch_model_profiles};
use flotilla_core::agents::{
    agent_descriptor, effort_options, effort_static_options, model_family_resolved_slug, static_antigravity_groups,
    static_cursor_groups, static_fallback_profiles,
};
use flotilla_core::domain::{AgentEffort, AgentKind, OpenCodeSubscription, SessionStatus, SessionWaitingReason};
use flotilla_core::git::{Git, GitCommitDetailFile, GitDiffStat, GitError, GitFileChangeKind};
use flotilla_core::store::{CoreProjectIcon, CoreProjectRecord, CoreSessionRecord};
use serde_json::{Value, json};

use crate::images;
use crate::model::{Card, Kind, effort_name, list, object, reason_name, status_name};

const MAXIMUM_FILE: u64 = 1_000_000;
const MAXIMUM_PAGE: i64 = 256 * 1024;
const FETCH_TIMEOUT_MS: u64 = 6_000;

pub struct Context {
    pub live: bool,
    pub diff: Option<GitDiffStat>,
    pub handoff: Vec<AgentKind>,
    pub cards: Vec<Card>,
    /// A phone answer was accepted but the stored status hasn't caught up.
    pub suppress_fallback: bool,
    pub relay_unavailable: bool,
}

/// A waiting session without an answerable card gets one naming the dialog: the
/// phone must never offer a prompt field then. The id is stable per reason.
fn cards(session: &CoreSessionRecord, context: &Context) -> Vec<Card> {
    if !context.cards.is_empty() {
        return context.cards.clone();
    }
    if session.status != Some(SessionStatus::WaitingForInput) || context.suppress_fallback {
        return vec![];
    }
    let (title, reason) = match session.waiting_reason {
        None => ("Waiting for input", 0),
        Some(SessionWaitingReason::Permission) => ("Permission prompt", 1),
        Some(SessionWaitingReason::Question) => ("Question", 2),
        Some(SessionWaitingReason::PlanApproval) => ("Plan approval", 3),
        Some(SessionWaitingReason::Ci) => ("CI Failing", 4),
    };
    let mut id = uuid::Uuid::parse_str(&session.id).unwrap_or_default().into_bytes();
    id[15] ^= 0xA5 ^ reason;
    vec![Card {
        id: uuid::Uuid::from_bytes(id).to_string().to_uppercase(),
        kind: Kind::NeedsTerminal { dialog_title: title.into() },
        subagent: None,
        raised_at: session.last_active_at_unix_ms,
        relay_unavailable: context.relay_unavailable.then_some(true),
    }]
}

fn session_summary(session: &CoreSessionRecord, context: &Context, cards: &[Card]) -> Value {
    let model = session.model.clone().or_else(|| agent_descriptor(session.agent).fallback_models.into_iter().next());
    let status = if cards.is_empty() { session.status } else { Some(SessionStatus::WaitingForInput) };
    let diff = context.diff.filter(|stat| stat.files > 0);
    object(json!({
        "id": session.id,
        "title": session.title,
        "agent": session.agent.case_name(),
        "model": model.unwrap_or("default".into()),
        "effort": session.effort.map(effort_name),
        "status": status.map(status_name),
        "waitingReason": session.waiting_reason.map(reason_name),
        "projectID": session.project_id.as_ref().filter(|id| uuid::Uuid::parse_str(id).is_ok()),
        "branch": session.worktree.as_ref().map(|worktree| &worktree.branch_name),
        "hasWorktree": session.worktree.is_some(),
        "isProcessLive": context.live && session.status != Some(SessionStatus::Crashed),
        "updatedAt": session.last_active_at_unix_ms,
        "diffStat": diff.map(|stat| json!({"files": stat.files, "additions": stat.additions, "deletions": stat.deletions})),
        "attentionSummary": cards.first().map(Card::attention_summary),
        "crashReason": (session.status == Some(SessionStatus::Crashed)).then_some("The agent process exited unexpectedly"),
        "handoffTargets": context.handoff.iter().map(|agent| agent.case_name()).collect::<Vec<_>>(),
        "hasTranscript": true,
        "reviewAcknowledged": false,
    }))
}

pub fn project_summary(project: &CoreProjectRecord) -> Value {
    let icon = project.icon.as_ref().map(|icon| match icon {
        CoreProjectIcon::Symbol { name } => json!({"symbol": {"name": name}}),
        CoreProjectIcon::Emoji { value } => json!({"emoji": {"_0": value}}),
        CoreProjectIcon::Custom { data } => {
            let shrunk = images::project_icon(data);
            json!({"custom": {"data": STANDARD.encode(shrunk.as_ref().unwrap_or(data))}})
        }
    });
    object(json!({"id": project.id, "name": project.name, "icon": icon, "accentColor": project.accent_color}))
}

/// `FleetSnapshot`. `projects` are `project_summary` values; `catalog` holds
/// `(agent, entry)` pairs.
pub fn fleet(
    machine: (&str, &str),
    sessions: &[CoreSessionRecord],
    projects: &[Value],
    catalog: &[(AgentKind, Value)],
    accent: &str,
    context: impl Fn(&CoreSessionRecord) -> Context,
) -> Value {
    let mut pending = Vec::new();
    // One id the phone can't parse would make it refuse the whole snapshot.
    let mut sessions: Vec<_> =
        sessions.iter().filter(|session| !session.is_unreadable && uuid::Uuid::parse_str(&session.id).is_ok()).collect();
    sessions.sort_by_key(|session| std::cmp::Reverse(session.last_active_at_unix_ms));
    let sessions: Vec<_> = sessions
        .into_iter()
        .map(|session| {
            let context = context(session);
            let cards = cards(session, &context);
            if !cards.is_empty() {
                pending.extend([json!(session.id), json!(cards)]);
            }
            session_summary(session, &context, &cards)
        })
        .collect();
    let entries: Vec<_> = catalog.iter().flat_map(|(agent, entry)| [json!(agent.case_name()), entry.clone()]).collect();
    json!({
        "macID": machine.0, "macName": machine.1, "sessions": sessions, "projects": projects,
        "catalog": {"entries": entries}, "pending": pending, "accentColor": accent,
    })
}

fn by_id<'a>(pending: &'a Value, id: &Value) -> Option<&'a Value> {
    list(pending).chunks_exact(2).find(|pair| &pair[0] == id).map(|pair| &pair[1])
}

pub fn fleet_delta(old: &Value, new: &Value, base: u64) -> Value {
    let before = list(&old["sessions"]);
    let changed: Vec<_> = list(&new["sessions"]).iter().filter(|session| !before.contains(session)).collect();
    let mut pending = Vec::new();
    for pair in list(&new["pending"]).chunks_exact(2) {
        if by_id(&old["pending"], &pair[0]) != Some(&pair[1]) {
            pending.extend_from_slice(pair);
        }
    }
    for pair in list(&old["pending"]).chunks_exact(2) {
        if by_id(&new["pending"], &pair[0]).is_none() {
            pending.extend([pair[0].clone(), json!([])]);
        }
    }
    let if_changed = |key: &str| (old[key] != new[key]).then(|| new[key].clone());
    object(json!({
        "baseRevision": base, "revision": base + 1,
        "orderedIDs": list(&new["sessions"]).iter().map(|session| &session["id"]).collect::<Vec<_>>(),
        "changed": changed, "pendingChanges": pending,
        "projects": if_changed("projects"), "catalog": if_changed("catalog"),
        "macName": if_changed("macName"), "accentColor": if_changed("accentColor"),
    }))
}

/// Models and efforts per agent: from the built-in tables, or — slowly — from
/// each agent's own CLI.
pub fn catalog(agents: &[AgentKind], subscription: OpenCodeSubscription, live: bool) -> Vec<(AgentKind, Value)> {
    agents.iter().map(|agent| (*agent, catalog_entry(*agent, subscription, live))).collect()
}

fn catalog_entry(agent: AgentKind, subscription: OpenCodeSubscription, live: bool) -> Value {
    let mut profiles = if live { fetch_model_profiles(agent, subscription, FETCH_TIMEOUT_MS) } else { vec![] };
    let options = if profiles.is_empty() {
        profiles = static_fallback_profiles(agent);
        effort_static_options(agent)
    } else {
        effort_options(agent, None, profiles.clone())
    };
    let mut families = vec![];
    if agent.bakes_effort_into_model_slug() {
        if live {
            families = fetch_model_families(agent, subscription, FETCH_TIMEOUT_MS);
        }
        if families.is_empty() {
            families = if agent == AgentKind::CursorAgent { static_cursor_groups() } else { static_antigravity_groups() };
        }
    }
    let models: Vec<Value> = if agent == AgentKind::CursorAgent {
        families
            .iter()
            .map(|family| {
                let slug = model_family_resolved_slug(family.clone(), Some(AgentEffort::Medium));
                let slug = slug.or(family.sole_slug.clone()).unwrap_or(family.base_slug.clone());
                json!({"slug": slug, "displayName": family.display_name})
            })
            .collect()
    } else {
        let option = |profile: &flotilla_core::agents::AgentModelProfile| {
            object(json!({"slug": profile.slug, "displayName": profile.display_name, "description": profile.description}))
        };
        profiles.iter().map(option).collect()
    };
    let descriptor = agent_descriptor(agent);
    // Pi offers "no effort chosen" and its own default model as choices.
    let has_own_default = agent == AgentKind::Pi;
    let default_model = models
        .first()
        .map(|model| model["slug"].clone())
        .or(descriptor.fallback_models.first().map(|model| json!(model)))
        .filter(|_| !has_own_default)
        .unwrap_or("".into());
    let default_effort = options.iter().find(|option| option.level == AgentEffort::Medium).or(options.first());
    let default_effort = default_effort.filter(|_| descriptor.supports_effort() && !has_own_default);
    let groups: Vec<_> = families
        .iter()
        .map(|family| {
            let variants = family.variants.iter().flat_map(|variant| [effort_name(variant.effort).into(), variant.slug.clone()]);
            object(json!({
                "baseSlug": family.base_slug, "displayName": family.display_name,
                "variants": variants.collect::<Vec<String>>(), "soleSlug": family.sole_slug,
            }))
        })
        .collect();
    object(json!({
        "models": models,
        "defaultModel": default_model,
        "effortLevels": options.iter().map(|option| effort_name(option.level)).collect::<Vec<_>>(),
        "defaultEffort": default_effort.map(|option| effort_name(option.level)),
        "effortLabels": options.iter().flat_map(|option| [effort_name(option.level), &option.label]).collect::<Vec<_>>(),
        "antigravityGroups": groups,
    }))
}

// MARK: - Git and files

fn file_diffs(files: Vec<GitCommitDetailFile>) -> Vec<Value> {
    files
        .into_iter()
        .map(|file| {
            let change = match file.kind {
                GitFileChangeKind::Added => json!({"added": {}}),
                GitFileChangeKind::Deleted => json!({"deleted": {}}),
                GitFileChangeKind::Renamed | GitFileChangeKind::Copied => {
                    json!({"renamed": {"from": file.previous_path.as_ref().unwrap_or(&file.path)}})
                }
                _ => json!({"modified": {}}),
            };
            let hunks = file.hunks.iter().map(|hunk| json!({"header": hunk.header, "lines": hunk.lines.iter().map(|line| diff_line(line)).collect::<Vec<_>>()}));
            json!({"path": file.path, "change": change, "hunks": hunks.collect::<Vec<_>>()})
        })
        .collect()
}

fn diff_line(line: &str) -> Value {
    let (kind, text) = match line.as_bytes().first() {
        Some(b'+') => ("added", &line[1..]),
        Some(b'-') => ("removed", &line[1..]),
        Some(b' ') => ("context", &line[1..]),
        _ => ("context", line),
    };
    json!({"kind": kind, "text": text})
}

pub fn diff(git: &Git, directory: &str, commit: Option<String>) -> Result<Value, GitError> {
    let files = match commit {
        Some(sha) => git.commit_detail(sha, directory.into())?.files,
        None => git.uncommitted_changes(directory.into())?,
    };
    Ok(json!({"diff": {"_0": file_diffs(files)}}))
}

pub fn commits(git: &Git, directory: &str) -> Result<Value, GitError> {
    let log = git.log(directory.into(), None, 0, 50)?;
    let unpushed = git.unpushed_shas(directory.into(), None).unwrap_or_default();
    let commits: Vec<_> = log
        .into_iter()
        .map(|commit| {
            json!({
                "hash": commit.sha, "subject": commit.subject, "author": commit.author_name,
                "date": (commit.author_date * 1000.0) as i64, "isPushed": !unpushed.contains(&commit.sha), "files": [],
            })
        })
        .collect();
    Ok(json!({"commits": {"_0": commits}}))
}

/// Reads part of a text file inside the session's directory. Anything that
/// resolves outside it — `..`, an absolute path, a symlink — is refused.
fn page(directory: &str, path: &str, offset: u64, maximum: u64) -> Option<(String, Option<u64>)> {
    let root = Path::new(directory).canonicalize().ok()?;
    let file = root.join(path).canonicalize().ok()?;
    if !file.starts_with(&root) {
        return None;
    }
    let metadata = file.metadata().ok()?;
    let size = metadata.len();
    // Opening a named pipe would block.
    if !metadata.is_file() || size > MAXIMUM_FILE || offset > size {
        return None;
    }
    let mut file = File::open(file).ok()?;
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = Vec::new();
    file.take(maximum.min(size - offset)).read_to_end(&mut bytes).ok()?;
    // Only a character cut off at the page's end may be missing.
    if let Err(error) = std::str::from_utf8(&bytes) {
        if error.error_len().is_some() || error.valid_up_to() == 0 {
            return None;
        }
        bytes.truncate(error.valid_up_to());
    }
    let next = offset + bytes.len() as u64;
    Some((String::from_utf8(bytes).ok()?, (next < size).then_some(next)))
}

pub fn file(directory: &str, path: &str) -> Value {
    let contents = page(directory, path, 0, MAXIMUM_FILE).filter(|page| page.1.is_none()).map(|page| page.0);
    json!({"file": object(json!({"contents": contents}))})
}

pub fn file_page(directory: &str, path: &str, offset: i64, maximum: i64) -> Result<Value, &'static str> {
    if offset < 0 || !(1..=MAXIMUM_PAGE).contains(&maximum) {
        return Err("Invalid file page.");
    }
    let (contents, next) = page(directory, path, offset as u64, maximum as u64).ok_or("The file couldn't be read.")?;
    Ok(json!({"filePage": object(json!({"contents": contents, "nextOffset": next, "isComplete": next.is_none()}))}))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::model::tests::golden;
    use flotilla_core::domain::SessionMode;

    pub fn session(id: &str, agent: AgentKind) -> CoreSessionRecord {
        CoreSessionRecord {
            id: id.into(),
            title: "T".into(),
            goal: String::new(),
            agent,
            model: None,
            effort: None,
            project_id: None,
            working_directory: "/".into(),
            worktree: None,
            status: Some(SessionStatus::Working),
            waiting_reason: None,
            status_changed_at_unix_ms: None,
            kanban_column_id: None,
            workflow_stage: None,
            starting_mode: SessionMode::Act,
            agent_session_id: None,
            native_transcript_path: None,
            pending_handoff: None,
            linked_issue: None,
            share: None,
            share_prompt_dismissed_pr: None,
            shared_from: None,
            terminal_scrollback: vec![],
            created_at_unix_ms: 0,
            last_active_at_unix_ms: 0,
            is_unreadable: false,
            unreadable_reason: None,
        }
    }

    fn context() -> Context {
        Context { live: true, diff: None, handoff: vec![], cards: vec![], suppress_fallback: false, relay_unavailable: false }
    }

    #[test]
    fn a_delta_matches_the_mac() {
        let old = golden("fleet")[0]["fleet"]["_0"].clone();
        let mut new = old.clone();
        new["pending"] = json!([]);
        new["accentColor"] = "blue".into();
        assert_eq!(fleet_delta(&old, &new, 0), golden("fleetDelta")[0]["fleetDelta"]["_0"]);
    }

    #[test]
    fn a_waiting_session_shows_a_stable_terminal_card() {
        let mut waiting = session("ABCDEF12-0000-4000-8000-00000000000F", AgentKind::Pi);
        waiting.status = Some(SessionStatus::WaitingForInput);
        let broken = session("not-a-uuid", AgentKind::Pi);
        let build = || fleet(("M", "N"), &[waiting.clone(), broken.clone()], &[], &[], "orange", |_| context());
        let snapshot = build();
        assert_eq!(list(&snapshot["sessions"]).len(), 1);
        assert_eq!(snapshot["pending"][1][0]["id"], "ABCDEF12-0000-4000-8000-0000000000AA");
        assert_eq!(snapshot, build());
        // Every key the Mac always writes is present.
        for key in golden("fleet")[0]["fleet"]["_0"].as_object().unwrap().keys() {
            assert!(snapshot.get(key).is_some(), "{key}");
        }
    }

    #[test]
    fn a_file_stays_inside_the_session_and_pages_on_characters() {
        let root = std::env::temp_dir().join(format!("companion-{}", crate::model::new_id()));
        let inside = root.join("inside");
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::write(root.join("secret"), "s").unwrap();
        std::fs::write(inside.join("a"), "aüb").unwrap();
        std::fs::write(inside.join("binary"), [0xff, 0xfe]).unwrap();
        std::os::unix::fs::symlink(root.join("secret"), inside.join("link")).unwrap();
        let directory = inside.to_str().unwrap();
        for path in ["../secret", "link", root.join("secret").to_str().unwrap(), "binary", "missing", "."] {
            assert_eq!(file(directory, path), json!({"file": {}}), "{path}");
        }
        assert_eq!(file(directory, "a")["file"]["contents"], "aüb");
        let first = file_page(directory, "a", 0, 2).unwrap();
        assert_eq!(first["filePage"], json!({"contents": "a", "nextOffset": 1, "isComplete": false}));
        assert_eq!(file_page(directory, "a", 1, 9).unwrap()["filePage"], json!({"contents": "üb", "isComplete": true}));
        assert!(file_page(directory, "a", -1, 9).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
