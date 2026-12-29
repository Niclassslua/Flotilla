//! Session sharing for both apps: the sender's side (prepare, publish,
//! unshare) and the recipient's (list, read, take over). No persistence of its
//! own: callers save the returned share / origin on the session record.
//! Blocking; call it off the UI thread.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use regex::Regex;
use sha2::{Digest, Sha256};

use super::package::{self, ShareCode, ShareManifest, ShareSender, ShareSessionInfo, ShareTranscriptInfo};
use super::redact::{RedactionHit, SecretRedactor, counts, resolve_worktree_token};
use crate::ci::gh::{self, GhPullRequestSummary};
use crate::domain::{AgentKind, SessionStatus, generate_branch_name};
use crate::git::Git;
use crate::git::share::{FetchedShare, REMOTE_PREFIX};
use crate::session::lifecycle::SessionRuntimeConfig;
use crate::store::{CoreSessionRecord, CoreSessionShareRecord, CoreShareOriginRecord, CoreWorktreeRecord};
use crate::transcript::handoff::{DESTINATIONS, HandoffTranscripts, can_read};
use crate::transcript::{CanonicalEntry, ResumeHandle, format_iso8601, pair_tool_calls, unix_seconds};

pub const REMOTE: &str = "origin";
const PULL_REQUEST_CHOICE_LIMIT: u32 = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Error))]
pub enum ShareError {
    Failed { message: String },
}

impl std::fmt::Display for ShareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self::Failed { message } = self;
        f.write_str(message)
    }
}

impl std::error::Error for ShareError {}

fn fail(message: impl ToString) -> ShareError {
    ShareError::Failed { message: message.to_string() }
}

type Result<T> = std::result::Result<T, ShareError>;

/// Everything the Share sheet shows, computed before anything leaves the
/// machine. Publishing it is a separate step.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ShareDraft {
    pub session: CoreSessionRecord,
    pub share_id: String,
    pub ref_name: String,
    pub login: String,
    /// `owner/repo` of `origin`, for display.
    pub repository: String,
    pub git_name: Option<String>,
    pub git_email: Option<String>,
    /// Sliced at the last compaction and already redacted.
    pub entries: Vec<CanonicalEntry>,
    pub hits: Vec<RedactionHit>,
    pub sliced_at_compaction: bool,
    pub head_branch: String,
    pub uncommitted_file_count: u64,
    /// What the sheet preselects: the PR already linked, else the branch's.
    pub pull_request: Option<i64>,
    /// `pull_request` first when open, then the repository's other open PRs.
    pub pull_request_choices: Vec<GhPullRequestSummary>,
    /// `public`, `private` or `internal`; `None` when gh couldn't tell.
    pub visibility: Option<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SharePublished {
    pub share: CoreSessionShareRecord,
    /// Shared, but the PR comment failed.
    pub comment_error: Option<String>,
}

/// One row of the import list. `manifest` is `None` when unreadable;
/// `problem` then says why.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ShareListing {
    pub share: FetchedShare,
    /// The project's checkout, or the bare cache for projectless viewing.
    pub repository: String,
    pub manifest: Option<ShareManifest>,
    pub problem: Option<String>,
}

impl ShareListing {
    pub fn can_open(&self) -> bool {
        self.manifest.is_some() && self.problem.is_none()
    }
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ShareTakeOver {
    pub worktree: CoreWorktreeRecord,
    pub handle: ResumeHandle,
    pub agent: AgentKind,
    /// Save this on the new session.
    pub origin: CoreShareOriginRecord,
}

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct ShareService {
    git: Git,
    gh: String,
    config: SessionRuntimeConfig,
    cache_dir: String,
    login: Mutex<Option<String>>,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl ShareService {
    /// `environment` must carry `HOME`; sensitive-looking values in it are
    /// masked wherever they appear in a shared transcript.
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    /// `gh_executable` defaults to `gh` on the augmented `PATH`.
    pub fn new(support_dir: String, environment: HashMap<String, String>, git_executable: Option<String>, gh_executable: Option<String>) -> Arc<Self> {
        let mut config = SessionRuntimeConfig::memory_default(Path::new(&support_dir));
        config.base_environment = environment;
        Arc::new(Self {
            git: Git::new(git_executable, HashMap::new()),
            gh: gh_executable.filter(|g| !g.is_empty()).unwrap_or_else(|| "gh".into()),
            config,
            cache_dir: Path::new(&support_dir).join("SharedSessions").to_string_lossy().into_owned(),
            login: Mutex::new(None),
        })
    }

    /// Why Share is disabled for `session`, or `None` when it can be offered.
    pub fn unavailable_reason(&self, session: CoreSessionRecord) -> Option<String> {
        unavailable_reason(&session)
    }

    /// Agents a share can be continued in: the handoff destinations. Cursor
    /// isn't one (its writer would run a model call with every check off).
    pub fn take_over_targets(&self) -> Vec<AgentKind> {
        DESTINATIONS.to_vec()
    }

    pub fn prepare(&self, session: CoreSessionRecord) -> Result<ShareDraft> {
        if let Some(reason) = self.unavailable_reason(session.clone()) {
            return Err(fail(reason));
        }
        let repo = session.working_directory.as_str();
        let remote_url = self.git.named_remote_url(REMOTE, repo).ok_or_else(|| fail("This repository has no origin remote to share to."))?;
        if self.git.uses_lfs(repo) && !self.git.lfs_installed(repo) {
            return Err(fail("This repository uses Git LFS; install git-lfs to share it."));
        }
        let (resumable, sliced) = self.transcripts()?.read_for_share(&session).map_err(fail)?;
        if !resumable.iter().any(CanonicalEntry::is_conversational) {
            return Err(fail("This session has no conversation to share yet."));
        }
        let login = self.login(repo)?;
        let redactor = SecretRedactor::new(&self.config.base_environment, Some(repo), self.home());
        let (entries, hits) = redactor.redact(resumable);
        let share_id = session.share.as_ref().map(|s| s.share_id.clone()).unwrap_or_else(mint_share_id);
        let head_branch = self.git.current_branch(repo.into()).ok().filter(|b| !b.is_empty()).unwrap_or_else(|| "HEAD".into());

        let mut warnings = vec![];
        if session.status == Some(SessionStatus::Working) {
            warnings.push("The agent is still working; the share captures this moment.".into());
        }
        for path in self.git.modified_submodules(repo) {
            warnings.push(format!("Changes inside submodule {path} are not included."));
        }
        let branch_pr = if head_branch == "HEAD" { None } else { gh::pull_request_number(&self.gh, repo, &head_branch).ok().flatten() };
        let suggested = session.share.as_ref().and_then(|s| s.pull_request).or(branch_pr);
        let open = gh::open_pull_requests(&self.gh, repo, PULL_REQUEST_CHOICE_LIMIT).unwrap_or_default();

        Ok(ShareDraft {
            ref_name: session.share.as_ref().map(|s| s.ref_name.clone()).unwrap_or_else(|| ref_name(&login, &session.title, &share_id)),
            share_id,
            login,
            repository: repository_name(&remote_url),
            git_name: self.git.config_value("user.name", repo),
            git_email: self.git.config_value("user.email", repo),
            entries,
            hits,
            sliced_at_compaction: sliced,
            uncommitted_file_count: self.git.uncommitted_file_count(repo),
            pull_request_choices: ordered_choices(open, suggested),
            pull_request: suggested,
            visibility: gh::repository_visibility(&self.gh, repo).ok(),
            warnings,
            head_branch,
            session,
        })
    }

    /// Snapshot, push, and the PR comment when `linking` names one. A failed
    /// comment after a successful push still returns the share.
    pub fn publish(&self, draft: ShareDraft, linking: Option<i64>) -> Result<SharePublished> {
        let session = &draft.session;
        let repo = session.working_directory.as_str();
        let shared_at = unix_ms(SystemTime::now());
        let goal = SecretRedactor::new(&self.config.base_environment, None, None).redact_secrets(&session.goal).0;
        let transcript = package::encode_transcript(&draft.entries);
        let user_turns = user_turns(&draft.entries);

        let message = format!("Flotilla share {}: {}", draft.share_id, session.title);
        let snapshot = self
            .git
            .create_share_snapshot(repo, &message, |head, dirty| {
                let manifest = ShareManifest {
                    format: package::MANIFEST_FORMAT.into(),
                    share_id: draft.share_id.clone(),
                    shared_at_unix_ms: shared_at,
                    sender: ShareSender { github_login: draft.login.clone(), git_name: draft.git_name.clone(), git_email: draft.git_email.clone() },
                    session: ShareSessionInfo {
                        title: session.title.clone(),
                        goal,
                        agent: session.agent,
                        model: session.model.clone(),
                        created_at_unix_ms: session.created_at_unix_ms,
                        linked_issue_number: session.linked_issue.as_ref().map(|i| i.number),
                        linked_issue_title: session.linked_issue.as_ref().map(|i| i.title.clone()),
                        linked_issue_url: session.linked_issue.as_ref().map(|i| i.url.clone()),
                    },
                    code: ShareCode { head_commit: head.into(), head_branch: draft.head_branch.clone(), has_uncommitted_changes: dirty, pull_request: linking },
                    transcript: ShareTranscriptInfo {
                        format: package::TRANSCRIPT_FORMAT.into(),
                        entry_count: draft.entries.len() as i64,
                        user_turns,
                        sliced_at_compaction: draft.sliced_at_compaction,
                        redactions: counts(&draft.hits),
                    },
                };
                Ok(vec![(package::MANIFEST_PATH.into(), manifest.encode()), (package::TRANSCRIPT_PATH.into(), transcript)])
            })
            .map_err(fail)?;
        self.git.push_share(&snapshot.sha, &draft.ref_name, REMOTE, repo).map_err(fail)?;

        let previous = session.share.as_ref();
        let mut share = CoreSessionShareRecord {
            share_id: draft.share_id.clone(),
            ref_name: draft.ref_name.clone(),
            last_snapshot_sha: snapshot.sha,
            shared_at_unix_ms: shared_at,
            pull_request: linking,
            comment_id: previous.and_then(|s| s.comment_id),
        };
        let comment = (|| {
            // Editing in place can't move a comment to another PR.
            if let Some(existing) = share.comment_id.filter(|_| previous.and_then(|s| s.pull_request) != linking) {
                gh::delete_comment(&self.gh, repo, existing)?;
                share.comment_id = None;
            }
            if let Some(pr) = linking {
                let body = comment_body(&draft.ref_name, &draft.login, session.agent, user_turns, shared_at);
                share.comment_id = Some(gh::upsert_comment(&self.gh, repo, pr, &body, share.comment_id)?);
            }
            Ok::<_, String>(())
        })();
        Ok(SharePublished { share, comment_error: comment.err() })
    }

    /// Removes the ref, then the comment: the ref holds the transcript, so a
    /// failure after it still leaves nothing readable.
    pub fn unshare(&self, session: CoreSessionRecord) -> Result<()> {
        let share = session.share.ok_or_else(|| fail("This session isn't shared."))?;
        let repo = session.working_directory.as_str();
        self.git.delete_remote_share(&share.ref_name, REMOTE, repo).map_err(fail)?;
        if let Some(id) = share.comment_id {
            gh::delete_comment(&self.gh, repo, id).map_err(fail)?;
        }
        Ok(())
    }

    /// The project's `origin`, fetched into the project's own repository.
    pub fn list_in_project(&self, project_root: String) -> Result<Vec<ShareListing>> {
        self.git.fetch_shares(REMOTE, &project_root).map_err(fail)?;
        self.listings(&project_root)
    }

    /// Any repository (URL, path or `owner/repo`), fetched into a bare cache.
    pub fn list_at_remote(&self, remote: String) -> Result<Vec<ShareListing>> {
        let url = normalized_remote(&remote);
        let cache = self.cache_repository(&url);
        self.git.init_bare_share_cache(&cache).map_err(fail)?;
        self.git.fetch_shares(&url, &cache).map_err(fail)?;
        self.listings(&cache)
    }

    /// One already-fetched share, e.g. for a viewer window that kept only the ref.
    pub fn listing(&self, share: FetchedShare, repository: String) -> ShareListing {
        let manifest = self.git.share_file(package::MANIFEST_PATH, &share.sha, &repository).ok().flatten();
        let (manifest, problem) = match manifest.map(|d| ShareManifest::decode(&d)) {
            None => (None, Some("Not a Flotilla share (no manifest).".to_string())),
            Some(Err(_)) => (None, Some("The share's manifest is unreadable.".to_string())),
            Some(Ok(m)) if !m.is_supported() => (Some(m), Some("Shared with a newer Flotilla — update to open it.".to_string())),
            Some(Ok(m)) => (Some(m), None),
        };
        ShareListing { share, repository, manifest, problem }
    }

    pub fn load_transcript(&self, listing: ShareListing) -> Result<Vec<CanonicalEntry>> {
        if !listing.can_open() {
            return Err(fail(listing.problem.unwrap_or_else(|| "This share can't be opened.".into())));
        }
        let data = self
            .git
            .share_file(package::TRANSCRIPT_PATH, &listing.share.sha, &listing.repository)
            .map_err(fail)?
            .ok_or_else(|| fail("The share has no transcript."))?;
        Ok(package::decode_transcript(&data))
    }

    /// `origin`'s URL, or `None` when the repository has none.
    pub fn origin_url(&self, repo: String) -> Option<String> {
        self.git.named_remote_url(REMOTE, &repo)
    }

    /// The signed-in GitHub login, cached for the service's lifetime.
    pub fn current_login(&self, repo: String) -> Result<String> {
        self.login(&repo)
    }

    /// `<headBranch>-<login>`, with `-2`, `-3`… while taken.
    pub fn default_branch_name(&self, manifest: ShareManifest, recipient_login: String, project_root: String) -> String {
        let head = if manifest.code.head_branch == "HEAD" { format!("shared-{}", manifest.share_id) } else { manifest.code.head_branch };
        let base = format!("{head}-{}", safe_login(&recipient_login));
        let mut candidate = base.clone();
        let mut n = 2;
        while self.git.branch_exists(&candidate, &project_root).unwrap_or(false) {
            candidate = format!("{base}-{n}");
            n += 1;
        }
        candidate
    }

    /// Worktree first, transcript second (its paths point into the new
    /// worktree). Everything created is removed again if a step fails.
    pub fn take_over(&self, listing: ShareListing, project_root: String, target: AgentKind, branch: String, worktree_base: String) -> Result<ShareTakeOver> {
        let manifest = listing.manifest.clone().filter(|_| listing.can_open()).ok_or_else(|| fail(listing.problem.clone().unwrap_or_else(|| "This share can't be opened.".into())))?;
        if !DESTINATIONS.contains(&target) {
            return Err(fail(format!("A shared session can't be continued in {}.", target.display_name())));
        }
        let transcripts = self.transcripts()?;
        let entries = self.load_transcript(listing.clone())?;
        let destination = Path::new(&worktree_base).join(&branch).to_string_lossy().into_owned();
        if let Some(parent) = Path::new(&destination).parent() {
            std::fs::create_dir_all(parent).map_err(fail)?;
        }
        self.git.check_out_share(&listing.share.sha, &branch, &destination, &project_root).map_err(fail)?;

        let id = uuid::Uuid::new_v4().to_string().to_lowercase();
        let mut entries = resolve_worktree_token(entries, &destination);
        let day = &format_iso8601(SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(manifest.shared_at_unix_ms.max(0) as u64))[..10];
        entries.push(CanonicalEntry::HandoffMarker {
            from: manifest.session.agent,
            to: target,
            reason: format!("Shared by @{} on {day}", manifest.sender.github_login),
            timestamp: SystemTime::now(),
        });
        match transcripts.write_entries(target, destination.clone(), pair_tool_calls(entries).entries, id.clone()) {
            Ok(handle) => Ok(ShareTakeOver {
                worktree: CoreWorktreeRecord { branch_name: branch, worktree_path: destination, base_checkout_path: project_root },
                handle,
                agent: target,
                origin: CoreShareOriginRecord {
                    sender_login: manifest.sender.github_login,
                    ref_name: listing.share.remote_ref,
                    snapshot_sha: listing.share.sha,
                    shared_at_unix_ms: manifest.shared_at_unix_ms,
                    source_agent: manifest.session.agent,
                },
            }),
            Err(error) => {
                let _ = transcripts.remove(target, &id, &destination);
                self.remove_worktree(&destination, &branch, &project_root);
                Err(fail(error))
            }
        }
    }

    /// Rollback for a take-over whose session couldn't be created afterwards.
    pub fn discard(&self, take_over: ShareTakeOver) {
        if let Ok(t) = self.transcripts() {
            let _ = t.remove(take_over.agent, &take_over.handle.native_session_id, &take_over.worktree.worktree_path);
        }
        self.remove_worktree(&take_over.worktree.worktree_path, &take_over.worktree.branch_name, &take_over.worktree.base_checkout_path);
    }
}

impl ShareService {
    fn transcripts(&self) -> Result<HandoffTranscripts<'_>> {
        HandoffTranscripts::new(&self.config).map_err(fail)
    }

    fn home(&self) -> Option<&str> {
        self.config.base_environment.get("HOME").map(String::as_str)
    }

    fn login(&self, repo: &str) -> Result<String> {
        let mut cached = self.login.lock().unwrap();
        if let Some(l) = cached.as_ref() {
            return Ok(l.clone());
        }
        let l = gh::current_login(&self.gh, repo).map_err(|_| fail("Sharing needs the GitHub CLI (gh), signed in, to name the share after your GitHub login."))?;
        *cached = Some(l.clone());
        Ok(l)
    }

    fn listings(&self, repository: &str) -> Result<Vec<ShareListing>> {
        let mut out: Vec<_> = self.git.fetched_shares(repository).map_err(fail)?.into_iter().map(|s| self.listing(s, repository.into())).collect();
        out.sort_by_key(|l| std::cmp::Reverse(l.manifest.as_ref().map_or(i64::MIN, |m| m.shared_at_unix_ms)));
        Ok(out)
    }

    fn cache_repository(&self, url: &str) -> String {
        let digest: String = Sha256::digest(url.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
        Path::new(&self.cache_dir).join(format!("{}.git", &digest[..16])).to_string_lossy().into_owned()
    }

    fn remove_worktree(&self, destination: &str, branch: &str, project_root: &str) {
        let _ = self.git.remove_worktree(destination.into(), project_root.into(), branch.into(), true);
        let _ = std::fs::remove_dir_all(destination);
    }
}

/// The pull request to prompt about: a collaborative project's session that
/// isn't linked to a PR, has stopped working, and whose branch has an open PR
/// the user hasn't declined.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn share_pull_request_to_offer(session: CoreSessionRecord, is_collaborative: bool, open_pull_request: Option<i64>) -> Option<i64> {
    let pr = open_pull_request?;
    (is_collaborative
        && session.status != Some(SessionStatus::Working)
        && session.share.as_ref().and_then(|s| s.pull_request).is_none()
        && session.share_prompt_dismissed_pr != Some(pr))
    .then_some(pr)
}

/// `owner/repo` is shorthand for its GitHub HTTPS URL; anything else is a
/// git URL or path as typed.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn normalized_share_remote(input: String) -> String {
    normalized_remote(&input)
}

fn normalized_remote(input: &str) -> String {
    let t = input.trim();
    let shorthand = Regex::new(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$").unwrap();
    if shorthand.is_match(t) { format!("https://github.com/{t}.git") } else { t.into() }
}

fn mint_share_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..8].to_lowercase()
}

fn safe_login(login: &str) -> String {
    Regex::new("[^a-z0-9-]+").unwrap().replace_all(&login.to_lowercase(), "-").into_owned()
}

/// `refs/flotilla/shares/<login>/<slug>-<id>`, slug as branch names make it.
fn ref_name(login: &str, title: &str, share_id: &str) -> String {
    let branch = generate_branch_name(title.into(), "00000000".into());
    let slug: String = branch["flotilla/".len()..branch.len() - 9].chars().take(40).collect();
    format!("{REMOTE_PREFIX}{}/{slug}-{share_id}", safe_login(login))
}

/// `git@github.com:a/b.git` and `https://github.com/a/b` → `a/b`.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn share_repository_name(remote_url: String) -> String {
    repository_name(&remote_url)
}

fn repository_name(remote_url: &str) -> String {
    let v = remote_url.trim();
    let v = v.strip_suffix(".git").unwrap_or(v);
    let parts: Vec<_> = v.split(['/', ':']).filter(|p| !p.is_empty()).collect();
    parts[parts.len().saturating_sub(2)..].join("/")
}

fn ordered_choices(open: Vec<GhPullRequestSummary>, first: Option<i64>) -> Vec<GhPullRequestSummary> {
    let (mut a, b): (Vec<_>, Vec<_>) = open.into_iter().partition(|p| Some(p.number) == first);
    a.extend(b);
    a
}

fn user_turns(entries: &[CanonicalEntry]) -> i64 {
    entries.iter().filter(|e| matches!(e, CanonicalEntry::UserMessage { .. })).count() as i64
}

fn unix_ms(t: SystemTime) -> i64 {
    (unix_seconds(t) * 1000.0).floor() as i64
}

/// No transcript content, prompts or paths: only that a session exists and
/// where to find it. The hidden marker identifies the comment if its id is lost.
fn comment_body(ref_name: &str, login: &str, agent: AgentKind, user_turns: i64, shared_at_ms: i64) -> String {
    let stamp = format_iso8601(SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(shared_at_ms.max(0) as u64));
    let stamp = format!("{}Z", &stamp[..19]);
    let prompts = if user_turns == 1 { "1 prompt".to_string() } else { format!("{user_turns} prompts") };
    format!(
        "<!-- flotilla:share ref={ref_name} -->\n🛟 **Flotilla session shared** by @{login} · {} · {prompts} · updated {stamp} UTC\n\n`{ref_name}`\n\nOpen in Flotilla → *Import Shared Session…* to read it or take it over.",
        agent.display_name()
    )
}

/// Why Share is disabled for `session`, or `None` when it can be offered.
pub fn unavailable_reason(session: &CoreSessionRecord) -> Option<String> {
    if session.project_id.is_none() {
        return Some("Only sessions in a git project can be shared.".into());
    }
    if !can_read(session.agent) {
        return Some(format!("{} sessions can't be shared yet.", session.agent.display_name()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn naming() {
        assert_eq!(ref_name("Alice.B", "Fix the login bug!", "ab12cd34"), "refs/flotilla/shares/alice-b/fix-the-login-bug-ab12cd34");
        assert_eq!(repository_name("git@github.com:a/b.git"), "a/b");
        assert_eq!(repository_name("https://github.com/a/b"), "a/b");
        assert_eq!(normalized_remote(" a/b "), "https://github.com/a/b.git");
        assert_eq!(normalized_remote("/tmp/x/y.git"), "/tmp/x/y.git");
        assert_eq!(mint_share_id().len(), 8);
        let open = || [7, 6, 5].map(|number| GhPullRequestSummary { number, title: "t".into(), head_ref_name: "b".into() }).to_vec();
        assert_eq!(ordered_choices(open(), Some(5)).iter().map(|p| p.number).collect::<Vec<_>>(), [5, 7, 6]);
        assert_eq!(ordered_choices(open(), None).iter().map(|p| p.number).collect::<Vec<_>>(), [7, 6, 5]);
        assert_eq!(
            comment_body("refs/flotilla/shares/a/x-1", "a", AgentKind::ClaudeCode, 1, 1_700_000_000_000),
            "<!-- flotilla:share ref=refs/flotilla/shares/a/x-1 -->\n🛟 **Flotilla session shared** by @a · Claude Code · 1 prompt · updated 2023-11-14T22:13:20Z UTC\n\n`refs/flotilla/shares/a/x-1`\n\nOpen in Flotilla → *Import Shared Session…* to read it or take it over."
        );
    }

    /// A share pushed by hand (no gh needed) is listed, read and taken over
    /// into Claude; the transcript lands with `<worktree>` resolved.
    #[test]
    fn recipient_lists_reads_and_takes_over() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("flotilla-share-svc-{}", uuid::Uuid::new_v4()));
        let home = root.join("home");
        let (remote, alice, bob) = (root.join("remote.git"), root.join("alice"), root.join("bob"));
        for d in [&remote, &alice, &home] {
            fs::create_dir_all(d).unwrap();
        }
        let env = HashMap::from([
            ("HOME".to_string(), home.to_string_lossy().into_owned()),
            ("GIT_CONFIG_COUNT".into(), "2".into()),
            ("GIT_CONFIG_KEY_0".into(), "user.name".into()),
            ("GIT_CONFIG_VALUE_0".into(), "T".into()),
            ("GIT_CONFIG_KEY_1".into(), "user.email".into()),
            ("GIT_CONFIG_VALUE_1".into(), "t@example.com".into()),
        ]);
        let git = Git::new(None, env.clone());
        let sh = |dir: &Path, args: &[&str]| assert!(git.run_raw(args, dir.to_str().unwrap(), None).unwrap().exit_code == 0, "{args:?}");
        sh(&remote, &["init", "--bare", "-q"]);
        sh(&alice, &["init", "-q", "-b", "main"]);
        fs::write(alice.join("a.txt"), "one\n").unwrap();
        sh(&alice, &["add", "-A"]);
        sh(&alice, &["commit", "-qm", "init"]);
        sh(&alice, &["remote", "add", "origin", remote.to_str().unwrap()]);
        sh(&alice, &["push", "-q", "origin", "main"]);

        let entries = vec![
            CanonicalEntry::UserMessage { text: "edit <worktree>/a.txt, codeword PELICAN-42".into(), timestamp: SystemTime::now() },
            CanonicalEntry::AssistantMessage { text: "done".into(), timestamp: SystemTime::now() },
        ];
        let snap = git
            .create_share_snapshot(alice.to_str().unwrap(), "m", |head, dirty| {
                let manifest = ShareManifest {
                    format: package::MANIFEST_FORMAT.into(), share_id: "ab12cd34".into(), shared_at_unix_ms: 1_700_000_000_000,
                    sender: ShareSender { github_login: "alice".into(), git_name: None, git_email: None },
                    session: ShareSessionInfo { title: "T".into(), goal: "G".into(), agent: AgentKind::CodexCli, model: None,
                        created_at_unix_ms: 0, linked_issue_number: None, linked_issue_title: None, linked_issue_url: None },
                    code: ShareCode { head_commit: head.into(), head_branch: "main".into(), has_uncommitted_changes: dirty, pull_request: None },
                    transcript: ShareTranscriptInfo { format: package::TRANSCRIPT_FORMAT.into(), entry_count: 2, user_turns: 1,
                        sliced_at_compaction: false, redactions: HashMap::new() },
                };
                Ok(vec![(package::MANIFEST_PATH.into(), manifest.encode()), (package::TRANSCRIPT_PATH.into(), package::encode_transcript(&entries))])
            })
            .unwrap();
        git.push_share(&snap.sha, "refs/flotilla/shares/alice/t-ab12cd34", "origin", alice.to_str().unwrap()).unwrap();
        sh(&root, &["clone", "-q", remote.to_str().unwrap(), bob.to_str().unwrap()]);

        let service = ShareService::new(root.join("support").to_string_lossy().into_owned(), env, None, None);
        let b = bob.to_string_lossy().into_owned();
        let listings = service.list_in_project(b.clone()).unwrap();
        assert_eq!(listings.len(), 1);
        assert!(listings[0].can_open());
        assert_eq!(service.load_transcript(listings[0].clone()).unwrap().len(), 2);
        // Projectless: same share through the bare cache.
        assert_eq!(service.list_at_remote(remote.to_string_lossy().into_owned()).unwrap().len(), 1);

        let branch = service.default_branch_name(listings[0].manifest.clone().unwrap(), "Bob".into(), b.clone());
        assert_eq!(branch, "main-bob");
        let wt = root.join("wts").to_string_lossy().into_owned();
        let taken = service.take_over(listings[0].clone(), b.clone(), AgentKind::ClaudeCode, branch, wt).unwrap();
        assert_eq!(taken.origin.sender_login, "alice");
        let written = fs::read_to_string(taken.handle.transcript_path.clone().unwrap()).unwrap();
        assert!(written.contains(&format!("edit {}/a.txt", taken.worktree.worktree_path)), "{written}");
        assert!(written.contains("PELICAN-42"));
        assert_eq!(fs::read_to_string(Path::new(&taken.worktree.worktree_path).join("a.txt")).unwrap(), "one\n");

        service.discard(taken.clone());
        assert!(!Path::new(&taken.worktree.worktree_path).exists());
        assert!(!git.branch_exists("main-bob", &b).unwrap());
        let _ = fs::remove_dir_all(root);
    }
}

