use super::{Check, CheckState, CiStatus, LocalTip, LogId, PollProblem, PullRequest};
use crate::runtime::command::{CommandError, CommandOutput, CommandSpec, run_command};
use crate::transcript::parse_iso8601;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

fn run(repo: &str, executable: &str, args: &[&str]) -> Result<CommandOutput, PollProblem> {
    run_command(
        CommandSpec {
            executable: executable.into(),
            arguments: args.iter().map(|arg| (*arg).into()).collect(),
            working_directory: Some(repo.into()),
            environment_overrides: HashMap::from([
                ("GH_PROMPT_DISABLED".into(), "1".into()),
                ("GIT_TERMINAL_PROMPT".into(), "0".into()),
            ]),
            removed_environment_keys: vec!["GH_REPO".into()],
            stdin: None,
            timeout_ms: Some(12_000),
        },
        None,
    )
    .map_err(|error| match error {
        CommandError::Timeout { .. } => PollProblem::Offline,
        CommandError::SpawnFailed { .. } if executable == "gh" => PollProblem::Other(
            "GitHub CLI (gh) could not start. Check that it is installed.".into(),
        ),
        _ => PollProblem::Other(error.to_string()),
    })
}

fn classify(stderr: &str) -> PollProblem {
    let lower = stderr.to_ascii_lowercase();
    let mentions = |phrases: &[&str]| phrases.iter().any(|phrase| lower.contains(phrase));
    if mentions(&[
        "gh auth login",
        "not logged in",
        "authentication",
        "http 401",
        "bad credentials",
    ]) {
        PollProblem::SignedOut
    } else if mentions(&[
        "none of the git remotes",
        "no git remotes",
        "not a git repository",
        "could not determine base repo",
    ]) {
        PollProblem::NotGitHub
    } else if mentions(&[
        "error connecting",
        "tls handshake",
        "timeout",
        "no such host",
        "network is",
        "connection refused",
    ]) {
        PollProblem::Offline
    } else {
        PollProblem::Other(if stderr.trim().is_empty() {
            "GitHub CLI could not load checks.".into()
        } else {
            stderr.trim().chars().take(400).collect()
        })
    }
}

fn output(result: CommandOutput) -> Result<String, PollProblem> {
    if result.exit_code == 0 {
        Ok(result.stdout)
    } else {
        Err(classify(&result.stderr))
    }
}

fn gh(repo: &str, args: &[&str]) -> Result<String, PollProblem> {
    output(run(repo, "gh", args)?)
}

fn decode<T: serde::de::DeserializeOwned>(json: &str) -> Result<T, PollProblem> {
    serde_json::from_str(json).map_err(|error| {
        PollProblem::Other(format!("GitHub CLI returned unreadable checks: {error}"))
    })
}

pub fn local_tip(repo: &str) -> Option<LocalTip> {
    let git = |args: &[&str]| output(run(repo, "git", args).ok()?).ok();
    let sha = git(&["rev-parse", "HEAD"])?.trim().to_owned();
    let unpushed = git(&["rev-list", "--count", &sha, "--not", "--remotes"])?
        .trim()
        .parse()
        .ok()?;
    let reflog = git(&["log", "-g", "--format=%H%x09%gs", "HEAD"]).unwrap_or_default();
    Some(LocalTip {
        sha,
        unpushed,
        pre_session_commits: reflog
            .lines()
            .rev()
            .filter_map(|line| line.split_once('\t'))
            .take_while(|(_, action)| {
                !["commit", "cherry-pick", "revert"]
                    .iter()
                    .any(|prefix| action.starts_with(prefix))
            })
            .map(|(sha, _)| sha.to_owned())
            .collect(),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pr {
    number: u64,
    url: String,
    state: String,
    #[serde(default)]
    is_draft: bool,
    review_decision: Option<String>,
    merge_state_status: Option<String>,
    head_ref_oid: String,
    status_check_rollup: Option<Vec<Payload>>,
}

#[derive(Deserialize)]
struct RestPage {
    check_runs: Vec<Payload>,
}

#[derive(Deserialize)]
struct Jobs {
    jobs: Vec<Payload>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Required {
    name: String,
    workflow: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Payload {
    #[serde(alias = "context")]
    name: Option<String>,
    workflow_name: Option<String>,
    status: Option<String>,
    state: Option<String>,
    conclusion: Option<String>,
    #[serde(alias = "detailsUrl", alias = "targetUrl", alias = "details_url")]
    url: Option<String>,
    database_id: Option<u64>,
    head_sha: Option<String>,
    #[serde(alias = "createdAt", alias = "started_at")]
    started_at: Option<String>,
    #[serde(alias = "updatedAt", alias = "completed_at")]
    completed_at: Option<String>,
    app: Option<App>,
}

#[derive(Deserialize)]
struct App {
    slug: String,
}

impl Payload {
    fn check(self) -> Option<Check> {
        let workflow = self.workflow_name.unwrap_or_default();
        let name = self
            .name
            .or_else(|| (!workflow.is_empty()).then(|| workflow.clone()))?;
        let status = self
            .status
            .or(self.state)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let conclusion = self
            .conclusion
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| status.clone())
            .to_ascii_lowercase();
        let state = match (status.as_str(), conclusion.as_str()) {
            ("pending" | "expected" | "queued" | "in_progress" | "requested" | "waiting", _) => {
                CheckState::Pending
            }
            (_, "success") => CheckState::Passing,
            (
                _,
                "failure" | "error" | "action_required" | "timed_out" | "startup_failure" | "stale",
            ) => CheckState::Failing,
            _ => CheckState::Skipped,
        };
        let duration = self
            .started_at
            .as_deref()
            .and_then(parse_iso8601)
            .zip(self.completed_at.as_deref().and_then(parse_iso8601))
            .and_then(|(start, end)| end.duration_since(start).ok())
            .filter(|_| state != CheckState::Pending);
        let log = self.url.as_deref().and_then(action_log);
        Some(Check {
            name,
            workflow,
            state,
            conclusion: conclusion.replace('_', " "),
            duration,
            url: self.url,
            log,
            required: None,
        })
    }
}

fn action_log(url: &str) -> Option<LogId> {
    let (_, path) = url.split_once("://")?;
    let path: Vec<_> = path.split('/').collect();
    if path.get(3..5)? != ["actions", "runs"] {
        return None;
    }
    let run = path.get(5)?.split(['?', '#']).next()?.parse().ok()?;
    let job = (path.get(6) == Some(&"job"))
        .then(|| path.get(7)?.split(['?', '#']).next()?.parse().ok())
        .flatten();
    Some(LogId { run, job })
}

fn pr_status(repo: &str, branch: &str, pr: Pr) -> CiStatus {
    let mut latest = HashMap::new();
    for row in pr.status_check_rollup.unwrap_or_default() {
        let timestamp = row
            .completed_at
            .as_deref()
            .or(row.started_at.as_deref())
            .and_then(parse_iso8601);
        if let Some(check) = row.check() {
            let item = latest
                .entry((check.workflow.clone(), check.name.clone()))
                .or_insert_with(|| (timestamp, check.clone()));
            if timestamp >= item.0 {
                *item = (timestamp, check);
            }
        }
    }
    let mut checks: Vec<_> = latest.into_values().map(|(_, check)| check).collect();
    if pr.state == "OPEN" && checks.iter().any(|c| c.state == CheckState::Failing) {
        // gh pr checks returns nonzero for pending and failing checks even with usable JSON.
        if let Ok(result) = run(
            repo,
            "gh",
            &[
                "pr",
                "checks",
                "--required",
                "--json",
                "name,workflow",
                "--",
                branch,
            ],
        ) {
            if let Ok(required) = decode::<Vec<Required>>(&result.stdout) {
                if !required.is_empty() {
                    let keys: HashSet<_> = required
                        .into_iter()
                        .map(|row| (row.workflow.unwrap_or_default(), row.name))
                        .collect();
                    for check in &mut checks {
                        check.required =
                            Some(keys.contains(&(check.workflow.clone(), check.name.clone())));
                    }
                }
            }
        }
    }
    CiStatus {
        commit: pr.head_ref_oid,
        checks,
        pull_request: Some(PullRequest {
            number: pr.number,
            url: pr.url,
            state: pr.state,
            draft: pr.is_draft,
            review: pr.review_decision.unwrap_or_default(),
            merge: pr.merge_state_status.unwrap_or_default(),
        }),
    }
}

/// Read CI for a worktree branch. Direct pushes are queried by the exact local SHA.
pub fn ci_status(repo: &str, branch: &str, sha: &str) -> Result<Option<CiStatus>, PollProblem> {
    let result = run(
        repo,
        "gh",
        &[
            "pr",
            "view",
            "--json",
            "number,url,state,isDraft,reviewDecision,headRefOid,mergeStateStatus,statusCheckRollup",
            "--",
            branch,
        ],
    )?;
    if result.exit_code == 0 {
        let pr: Pr = decode(&result.stdout)?;
        if pr.state == "OPEN" || pr.head_ref_oid == sha {
            return Ok(Some(pr_status(repo, branch, pr)));
        }
    } else if !result
        .stderr
        .to_ascii_lowercase()
        .contains("no pull requests found")
    {
        return Err(classify(&result.stderr));
    }
    if sha.is_empty() {
        return Ok(None);
    }
    let runs = gh(
        repo,
        &[
            "run",
            "list",
            "--commit",
            sha,
            "--limit",
            "20",
            "--json",
            "databaseId,workflowName,status,conclusion,url,headSha,createdAt,updatedAt",
        ],
    )?;
    let mut workflows = HashSet::new();
    let mut checks = Vec::new();
    for row in decode::<Vec<Payload>>(&runs)? {
        if row.head_sha.as_deref() != Some(sha) || !workflows.insert(row.workflow_name.clone()) {
            continue;
        }
        let run = row.database_id;
        if let Some(check) = row.check() {
            checks.extend(workflow_checks(repo, run, check));
        }
    }

    // Actions jobs are already represented above. The commit API also covers third-party checks.
    let path = format!("repos/{{owner}}/{{repo}}/commits/{sha}/check-runs?per_page=100");
    let api_checks = gh(repo, &["api", "--paginate", "--slurp", &path])
        .and_then(|json| decode::<Vec<RestPage>>(&json));
    match api_checks {
        Ok(pages) => {
            let mut seen = HashSet::new();
            for row in pages.into_iter().flat_map(|page| page.check_runs) {
                if !checks.is_empty()
                    && row
                        .app
                        .as_ref()
                        .is_some_and(|app| app.slug == "github-actions")
                    && !workflows.is_empty()
                {
                    continue;
                }
                if let Some(check) = row.check() {
                    if seen.insert(check.name.clone()) {
                        checks.push(check);
                    }
                }
            }
        }
        Err(problem) if checks.is_empty() => return Err(problem),
        Err(_) => {}
    }
    Ok((!checks.is_empty()).then(|| CiStatus {
        commit: sha.into(),
        checks,
        pull_request: None,
    }))
}

fn workflow_checks(repo: &str, run: Option<u64>, mut check: Check) -> Vec<Check> {
    let Some(run) = run else {
        return vec![check];
    };
    check.log = Some(LogId { run, job: None });
    if matches!(check.state, CheckState::Failing | CheckState::Pending) {
        if let Ok(jobs) = gh(repo, &["run", "view", &run.to_string(), "--json", "jobs"])
            .and_then(|json| decode::<Jobs>(&json))
        {
            let jobs: Vec<_> = jobs
                .jobs
                .into_iter()
                .filter_map(|row| {
                    let job = row.database_id;
                    let mut job_check = row.check()?;
                    job_check.workflow = check.workflow.clone();
                    job_check.log = Some(LogId { run, job });
                    Some(job_check)
                })
                .collect();
            // The workflow can fail before any job reports the cause.
            if jobs.iter().any(|job| job.state == check.state) {
                return jobs;
            }
        }
    }
    vec![check]
}

pub fn check_log_excerpt(repo: &str, log: LogId) -> Result<String, PollProblem> {
    let text = if let Some(job) = log.job {
        let path = format!("repos/{{owner}}/{{repo}}/actions/jobs/{job}/logs");
        gh(repo, &["api", &path])?
    } else {
        gh(repo, &["run", "view", &log.run.to_string(), "--log-failed"])?
    };
    Ok(excerpt(&text))
}

fn excerpt(text: &str) -> String {
    let lines: Vec<_> = text.lines().collect();
    let mut nearby = vec![false; lines.len()];
    for (index, line) in lines.iter().enumerate() {
        if [
            "##[error]",
            "error:",
            "FAILED",
            "FAIL ",
            "AssertionError",
            "panic:",
            "Traceback",
            "XCTAssert",
        ]
        .iter()
        .any(|marker| line.contains(marker))
        {
            let start = index.saturating_sub(3);
            let end = (index + 7).min(lines.len());
            nearby[start..end].fill(true);
        }
    }
    if !nearby.iter().any(|keep| *keep) {
        let start = lines.len().saturating_sub(80);
        nearby[start..].fill(true);
    }
    let mut text = String::new();
    let mut previous = None;
    for (index, (line, keep)) in lines.into_iter().zip(nearby).enumerate() {
        if !keep {
            continue;
        }
        if previous.is_some_and(|prev| index > prev + 1) {
            text.push_str("…\n");
        }
        let line = line.trim_start_matches('\u{feff}');
        let line = line
            .split_once(' ')
            .filter(|(stamp, _)| {
                stamp.ends_with('Z') && stamp.starts_with(|c: char| c.is_ascii_digit())
            })
            .map_or(line, |(_, rest)| rest);
        text.extend(line.chars().filter(|ch| !ch.is_control()));
        text.push('\n');
        if text.len() >= 12_000 {
            text.truncate(text.floor_char_boundary(12_000));
            break;
        }
        previous = Some(index);
    }
    text.trim().into()
}

// MARK: - Session sharing

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct GhPullRequestSummary {
    pub number: i64,
    pub title: String,
    pub head_ref_name: String,
}

fn gh_text(exe: &str, repo: &str, args: &[&str]) -> Result<String, String> {
    run(repo, exe, args).and_then(output).map(|s| s.trim().to_string()).map_err(|p| p.to_string())
}

fn gone(o: &CommandOutput) -> bool {
    o.stderr.contains("404") || o.stdout.contains("Not Found")
}

pub fn current_login(exe: &str, repo: &str) -> Result<String, String> {
    gh_text(exe, repo, &["api", "user", "-q", ".login"]).and_then(|l| if l.is_empty() { Err("gh returned no login".into()) } else { Ok(l) })
}

/// `public`, `private` or `internal`.
pub fn repository_visibility(exe: &str, repo: &str) -> Result<String, String> {
    gh_text(exe, repo, &["repo", "view", "--json", "visibility", "-q", ".visibility"]).map(|v| v.to_lowercase())
}

/// `branch`'s pull request, open or not; `None` when it has none.
pub fn pull_request_number(exe: &str, repo: &str, branch: &str) -> Result<Option<i64>, String> {
    let o = run(repo, exe, &["pr", "view", branch, "--json", "number", "-q", ".number"]).map_err(|p| p.to_string())?;
    if o.exit_code == 0 {
        return Ok(o.stdout.trim().parse().ok());
    }
    if o.stderr.to_lowercase().contains("no pull requests found") { Ok(None) } else { Err(classify(&o.stderr).to_string()) }
}

pub fn open_pull_requests(exe: &str, repo: &str, limit: u32) -> Result<Vec<GhPullRequestSummary>, String> {
    let json = gh_text(exe, repo, &["pr", "list", "--state", "open", "--limit", &limit.to_string(), "--json", "number,title,headRefName"])?;
    serde_json::from_str(&json).map_err(|e| e.to_string())
}

/// Edits `comment_id` in place when it still exists, else creates a comment.
pub fn upsert_comment(exe: &str, repo: &str, pull_request: i64, body: &str, comment_id: Option<i64>) -> Result<i64, String> {
    let body_arg = format!("body={body}");
    if let Some(id) = comment_id {
        let path = format!("repos/{{owner}}/{{repo}}/issues/comments/{id}");
        let o = run(repo, exe, &["api", "-X", "PATCH", &path, "-f", &body_arg, "-q", ".id"]).map_err(|p| p.to_string())?;
        if o.exit_code == 0 {
            if let Ok(id) = o.stdout.trim().parse() {
                return Ok(id);
            }
        } else if !gone(&o) {
            return Err(classify(&o.stderr).to_string());
        }
    }
    let path = format!("repos/{{owner}}/{{repo}}/issues/{pull_request}/comments");
    let created = gh_text(exe, repo, &["api", "-X", "POST", &path, "-f", &body_arg, "-q", ".id"])?;
    created.parse().map_err(|_| format!("gh returned no comment id: {created}"))
}

/// A comment that is already gone counts as deleted.
pub fn delete_comment(exe: &str, repo: &str, id: i64) -> Result<(), String> {
    let path = format!("repos/{{owner}}/{{repo}}/issues/comments/{id}");
    let o = run(repo, exe, &["api", "-X", "DELETE", &path]).map_err(|p| p.to_string())?;
    if o.exit_code == 0 || gone(&o) { Ok(()) } else { Err(classify(&o.stderr).to_string()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_legacy_status_and_action_job_rollup() {
        let legacy: Payload = decode(
            r#"{"context":"Buildkite","state":"ERROR","targetUrl":"https://buildkite.example/x"}"#,
        )
        .unwrap();
        assert_eq!(legacy.check().unwrap().state, CheckState::Failing);
        let job: Payload = decode(r#"{"name":"tests","status":"COMPLETED","conclusion":"TIMED_OUT","detailsUrl":"https://github.com/x/y/actions/runs/42/job/19","startedAt":"2026-03-01T10:00:00Z","completedAt":"2026-03-01T10:01:00Z"}"#).unwrap();
        let job = job.check().unwrap();
        assert_eq!(job.state, CheckState::Failing);
        assert_eq!(
            job.log,
            Some(LogId {
                run: 42,
                job: Some(19)
            })
        );
        assert_eq!(job.duration.unwrap().as_secs(), 60);
    }

    #[test]
    fn excerpt_keeps_failure_before_long_cleanup_and_strips_control_bytes() {
        let log = format!(
            "2026-11-18T10:00:01Z \x1b##[error]AssertionError: expected 2\n{}",
            "cleanup\n".repeat(200)
        );
        let result = excerpt(&log);
        assert!(result.starts_with("##[error]AssertionError: expected 2"));
        assert!(result.lines().count() < 10);
    }
}
