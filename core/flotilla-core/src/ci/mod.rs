//! CI results, their presentation, and per-worktree polling policy.

pub mod gh;
pub use gh::{check_log_excerpt, ci_status, local_tip};

use crate::domain::SessionStatus;
use std::time::{Duration, Instant};

pub const TIP_INTERVAL: Duration = Duration::from_secs(20);
const PENDING_INTERVAL: Duration = Duration::from_secs(30);
const SETTLED_INTERVAL: Duration = Duration::from_secs(180);
const ERROR_INTERVAL: Duration = Duration::from_secs(600);
const AWAITING_WINDOW: Duration = Duration::from_secs(120);
const FIX_GRACE: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CheckState {
    Failing,
    Pending,
    Passing,
    Skipped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LogId {
    pub run: u64,
    pub job: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub workflow: String,
    pub state: CheckState,
    pub conclusion: String,
    pub duration: Option<Duration>,
    pub url: Option<String>,
    pub log: Option<LogId>,
    pub required: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub url: String,
    pub state: String,
    pub draft: bool,
    pub review: String,
    pub merge: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CiStatus {
    pub commit: String,
    pub checks: Vec<Check>,
    pub pull_request: Option<PullRequest>,
}

impl CiStatus {
    pub fn actionable(&self) -> bool {
        self.pull_request
            .as_ref()
            .is_none_or(|pr| pr.state == "OPEN")
    }

    pub fn blocking_failure(&self) -> bool {
        self.checks
            .iter()
            .any(|check| check.state == CheckState::Failing && check.required != Some(false))
    }

    fn pending(&self) -> bool {
        self.checks
            .iter()
            .any(|check| check.state == CheckState::Pending)
    }

    /// Build a single prompt using the available check details. Delivery belongs to
    /// the explicit user action in the client.
    pub fn fix_prompt(
        &self,
        branch: &str,
        excerpt: impl Fn(LogId) -> Option<String>,
    ) -> Option<String> {
        if !self.actionable() {
            return None;
        }
        let blocking = self.blocking_failure();
        let failures: Vec<_> = self
            .checks
            .iter()
            .filter(|check| {
                check.state == CheckState::Failing && (!blocking || check.required != Some(false))
            })
            .collect();
        if failures.is_empty() {
            return None;
        }
        let mut prompt = format!(
            "CI failed on {branch} at commit {}.\n",
            short_sha(&self.commit)
        );
        let budget = 12_000 / failures.len();
        for check in failures {
            prompt.push_str(&format!("\n## {}", check.name));
            if !check.workflow.is_empty() && check.workflow != check.name {
                prompt.push_str(&format!(" ({})", check.workflow));
            }
            prompt.push('\n');
            if let Some(url) = &check.url {
                prompt.push_str(&format!("Details: {url}\n"));
            }
            if let Some(log) = check.log {
                let mut command = format!("gh run view {}", log.run);
                if let Some(job) = log.job {
                    command.push_str(&format!(" --job {job}"));
                }
                prompt.push_str(&format!("Full log: `{command} --log-failed`\n"));
                if let Some(log) = excerpt(log) {
                    let end = log.floor_char_boundary(budget.min(log.len()));
                    prompt.push_str("\nLog excerpt:\n");
                    prompt.push_str(&log[..end]);
                    prompt.push('\n');
                }
            }
        }
        prompt.push_str("\nFind the cause, fix it, and push the fix.");
        Some(
            prompt
                .chars()
                .filter(|ch| *ch == '\n' || !ch.is_control())
                .collect(),
        )
    }
}

pub fn short_sha(sha: &str) -> &str {
    &sha[..sha.floor_char_boundary(7.min(sha.len()))]
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalTip {
    pub sha: String,
    pub unpushed: u64,
    pub pre_session_commits: std::collections::HashSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PollProblem {
    SignedOut,
    NotGitHub,
    Offline,
    Other(String),
}

impl std::fmt::Display for PollProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::SignedOut => "Sign in with gh auth login, then refresh.",
            Self::NotGitHub => "Checks need a repository with a GitHub remote.",
            Self::Offline => "GitHub can’t be reached. Check your connection and try again.",
            Self::Other(message) => message,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Merged,
    Closed,
    Failing,
    Conflict,
    Running,
    ChangesRequested,
    Draft,
    WaitingForReview,
    Blocked,
    ReadyToMerge,
    Passing,
    CommitPassing,
    Skipped,
    NotPushed,
    NoChecks,
}

impl Verdict {
    pub fn title(self) -> &'static str {
        match self {
            Self::Merged => "Merged",
            Self::Closed => "Closed",
            Self::Failing => "Failing",
            Self::Conflict => "Merge conflict",
            Self::Running => "Running",
            Self::ChangesRequested => "Changes requested",
            Self::Draft => "Draft",
            Self::WaitingForReview => "Waiting for review",
            Self::Blocked => "Blocked by branch rules",
            Self::ReadyToMerge => "Ready to merge",
            Self::Passing => "Checks passing",
            Self::CommitPassing => "Commit passing",
            Self::Skipped => "Checks skipped",
            Self::NotPushed => "Not pushed",
            Self::NoChecks => "No checks",
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    status: Option<CiStatus>,
    pub tip: Option<LocalTip>,
    pub problem: Option<PollProblem>,
    pub loaded: bool,
    pub show_before_first_commit: bool,
    dismissed: Option<String>,
    fix: Option<(String, Instant)>,
    awaiting_until: Option<Instant>,
    next_poll: Option<Instant>,
    next_probe: Option<Instant>,
}

impl Snapshot {
    pub fn status(&self) -> Option<&CiStatus> {
        self.status.as_ref().filter(|status| {
            self.show_before_first_commit
                || status.pull_request.is_some()
                || !self
                    .tip
                    .as_ref()
                    .is_some_and(|tip| tip.pre_session_commits.contains(&status.commit))
        })
    }

    pub fn waiting_for_first_commit(&self) -> bool {
        self.status().is_none()
            && !self.show_before_first_commit
            && self
                .tip
                .as_ref()
                .is_some_and(|tip| tip.pre_session_commits.contains(&tip.sha))
    }

    pub fn awaiting_ci(&self, now: Instant) -> bool {
        self.awaiting_until.is_some_and(|until| now < until)
            && !self.status().is_some_and(|status| {
                !status.checks.is_empty()
                    && self
                        .tip
                        .as_ref()
                        .is_some_and(|tip| tip.sha == status.commit)
            })
    }

    pub fn older_commit(&self) -> bool {
        self.status()
            .zip(self.tip.as_ref())
            .is_some_and(|(status, tip)| status.actionable() && status.commit != tip.sha)
    }

    pub fn stale(&self) -> bool {
        self.older_commit() || (self.status().is_some() && self.problem.is_some())
    }

    pub fn verdict(&self) -> Verdict {
        let Some(status) = self
            .status()
            .filter(|s| s.pull_request.is_some() || !s.checks.is_empty())
        else {
            return if self.tip.as_ref().is_some_and(|tip| tip.unpushed > 0) {
                Verdict::NotPushed
            } else {
                Verdict::NoChecks
            };
        };
        let pr = status.pull_request.as_ref();
        match pr.map(|pr| pr.state.as_str()) {
            Some("MERGED") => return Verdict::Merged,
            Some("CLOSED") => return Verdict::Closed,
            _ => {}
        }
        if status.blocking_failure() {
            return Verdict::Failing;
        }
        if pr.is_some_and(|pr| pr.merge == "DIRTY") {
            return Verdict::Conflict;
        }
        if status.pending() {
            return Verdict::Running;
        }
        let skipped = !status.checks.is_empty()
            && status.checks.iter().all(|c| c.state == CheckState::Skipped);
        let Some(pr) = pr else {
            return if skipped {
                Verdict::Skipped
            } else {
                Verdict::CommitPassing
            };
        };
        match (pr.review.as_str(), pr.draft, pr.merge.as_str()) {
            ("CHANGES_REQUESTED", _, _) => Verdict::ChangesRequested,
            (_, true, _) => Verdict::Draft,
            ("REVIEW_REQUIRED", _, _) => Verdict::WaitingForReview,
            (_, _, "BLOCKED") => Verdict::Blocked,
            (_, _, "CLEAN" | "UNSTABLE" | "HAS_HOOKS") => Verdict::ReadyToMerge,
            _ if status.checks.is_empty() => Verdict::NoChecks,
            _ if skipped => Verdict::Skipped,
            _ => Verdict::Passing,
        }
    }

    pub fn dismiss(&mut self, commit: &str) {
        if self
            .status()
            .is_some_and(|s| s.commit == commit && s.actionable() && s.blocking_failure())
        {
            self.dismissed = Some(commit.into());
        }
    }

    pub fn restore_dismissal(&mut self, support_dir: &std::path::Path, id: &str) {
        self.dismissed =
            dismissal_path(support_dir, id).and_then(|path| std::fs::read_to_string(path).ok());
    }

    pub fn save_dismissal(&self, support_dir: &std::path::Path, id: &str) -> Result<(), String> {
        let path = dismissal_path(support_dir, id).ok_or("Invalid session ID")?;
        if let Some(commit) = &self.dismissed {
            crate::transcript::write_atomically(&path, commit.as_bytes())
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    pub fn dismissed(&self) -> bool {
        self.status()
            .is_some_and(|s| self.dismissed.as_deref() == Some(&s.commit))
    }

    pub fn start_fix(&mut self, commit: String, now: Instant) {
        self.fix = Some((commit, now));
        self.refresh();
    }

    pub fn fixing(&self, session: Option<SessionStatus>, now: Instant) -> bool {
        self.fix.as_ref().is_some_and(|(commit, sent)| {
            self.status()
                .is_some_and(|s| s.commit == *commit && s.actionable())
                && (session == Some(SessionStatus::Working)
                    || now.saturating_duration_since(*sent) < FIX_GRACE)
        })
    }

    pub fn needs_you(&self, session: Option<SessionStatus>, now: Instant) -> bool {
        self.status()
            .is_some_and(|s| s.actionable() && s.blocking_failure())
            && !self.dismissed()
            && !self.fixing(session, now)
    }

    pub fn refresh(&mut self) {
        self.next_poll = None;
        self.next_probe = None;
    }

    pub fn probe_due(&self, now: Instant) -> bool {
        self.next_probe.is_none_or(|next| now >= next)
    }

    pub fn record_tip(&mut self, tip: Option<LocalTip>, now: Instant) {
        self.next_probe = Some(now + TIP_INTERVAL);
        if let Some(tip) = tip {
            if self.tip.as_ref().is_some_and(|old| old != &tip) {
                let new_sha = self.tip.as_ref().is_some_and(|old| old.sha != tip.sha);
                if new_sha
                    || (tip.unpushed == 0
                        && self.status.as_ref().is_none_or(|s| s.commit != tip.sha))
                {
                    self.awaiting_until = Some(now + AWAITING_WINDOW);
                    // A change warrants a fresh read, while connection errors retain backoff.
                    if self.problem.is_none() {
                        self.next_poll = None;
                    }
                }
            }
            self.tip = Some(tip);
        }
    }

    pub fn poll_due(&self, now: Instant) -> bool {
        if self.next_poll.is_none() {
            return true;
        }
        let closed_at_tip = self.status.as_ref().is_some_and(|status| {
            !status.actionable() && self.tip.as_ref().is_none_or(|tip| tip.sha == status.commit)
        });
        !closed_at_tip && self.next_poll.is_some_and(|next| now >= next)
    }

    pub fn record_poll(&mut self, result: Result<Option<CiStatus>, PollProblem>, now: Instant) {
        self.loaded = true;
        match result {
            Ok(status) => {
                self.problem = None;
                if status.is_some()
                    || self
                        .status
                        .as_ref()
                        .is_none_or(|s| s.checks.is_empty() || !s.actionable())
                {
                    self.status = status;
                }
                if self.fix.as_ref().is_some_and(|(commit, _)| {
                    self.status.as_ref().is_none_or(|s| s.commit != *commit)
                }) {
                    self.fix = None;
                }
                let interval = if self.status.as_ref().is_some_and(CiStatus::pending)
                    || self.awaiting_ci(now)
                {
                    PENDING_INTERVAL
                } else {
                    SETTLED_INTERVAL
                };
                self.next_poll = Some(now + interval);
            }
            Err(problem) => {
                self.problem = Some(problem);
                self.next_poll = Some(now + ERROR_INTERVAL);
            }
        }
    }
}

fn dismissal_path(support_dir: &std::path::Path, id: &str) -> Option<std::path::PathBuf> {
    let id = uuid::Uuid::parse_str(id).ok()?;
    Some(support_dir.join(format!("ci-dismissed-{id}")))
}

#[derive(Clone, Copy)]
pub enum Fixture {
    Pending,
    Passing,
    Failing,
    Stale,
}

impl Fixture {
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "ci-pending" => Some(Self::Pending),
            "ci-passing" => Some(Self::Passing),
            "ci-failing" => Some(Self::Failing),
            "ci-stale" => Some(Self::Stale),
            _ => None,
        }
    }

    pub fn snapshot(self, now: Instant) -> Snapshot {
        let (state, conclusion) = match self {
            Self::Pending => (CheckState::Pending, "In progress"),
            Self::Passing => (CheckState::Passing, "Success"),
            Self::Failing | Self::Stale => (CheckState::Failing, "Failure"),
        };
        let mut snapshot = Snapshot::default();
        snapshot.record_tip(
            Some(LocalTip {
                sha: if matches!(self, Self::Stale) {
                    "a208f42"
                } else {
                    "bd67e52"
                }
                .into(),
                unpushed: 0,
                pre_session_commits: Default::default(),
            }),
            now,
        );
        snapshot.record_poll(
            Ok(Some(CiStatus {
                commit: "bd67e52".into(),
                checks: vec![
                    Check {
                        name: "Linux build".into(),
                        workflow: "CI".into(),
                        state,
                        conclusion: conclusion.into(),
                        duration: (state != CheckState::Pending).then_some(Duration::from_secs(67)),
                        url: None,
                        log: Some(LogId {
                            run: 1,
                            job: Some(2),
                        }),
                        required: Some(true),
                    },
                    Check {
                        name: "Core tests".into(),
                        workflow: "CI".into(),
                        state: CheckState::Passing,
                        conclusion: "Success".into(),
                        duration: Some(Duration::from_secs(24)),
                        url: None,
                        log: None,
                        required: Some(true),
                    },
                ],
                pull_request: None,
            })),
            now,
        );
        snapshot
    }
}

#[cfg(test)]
mod tests;
