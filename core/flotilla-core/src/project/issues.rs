use std::collections::HashMap;

use serde::{Deserialize, de::DeserializeOwned};

use crate::{
    runtime::{CommandSpec, locate_executable, run_command},
    store::CoreIssueLinkRecord,
};

const FIELDS: &str = "number,title,url,labels,author,updatedAt";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueSummary {
    pub number: i64,
    pub title: String,
    pub url: String,
    pub labels: Vec<IssueLabel>,
    pub author: Option<IssueAuthor>,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
pub struct IssueLabel {
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct IssueAuthor {
    pub login: String,
}

#[derive(Debug, Deserialize)]
pub struct IssueDetail {
    #[serde(flatten)]
    pub summary: IssueSummary,
    pub body: String,
}

impl IssueDetail {
    pub fn link(&self) -> CoreIssueLinkRecord {
        CoreIssueLinkRecord {
            number: self.summary.number,
            title: self.summary.title.clone(),
            url: self.summary.url.clone(),
        }
    }

    pub fn goal(&self) -> String {
        let issue = &self.summary;
        let mut goal = format!("#{} {}", issue.number, issue.title);
        if !self.body.trim().is_empty() {
            goal.push_str("\n\n");
            goal.push_str(self.body.trim());
        }
        goal.push_str(&format!(
            "\n\nThis is GitHub issue #{} ({}). Reference it in the pull request (\"Closes #{}\").",
            issue.number, issue.url, issue.number
        ));
        goal
    }
}

#[derive(Debug)]
pub enum GhError {
    Missing,
    Failed(String),
}

impl std::fmt::Display for GhError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing => write!(
                formatter,
                "GitHub CLI Not Found. Install gh to load issues."
            ),
            Self::Failed(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for GhError {}

pub fn open_issues(repository: &str, query: &str) -> Result<Vec<IssueSummary>, GhError> {
    let mut args = vec![
        "issue", "list", "--state", "open", "--limit", "100", "--json", FIELDS,
    ];
    if !query.trim().is_empty() {
        args.extend(["--search", query.trim()]);
    }
    gh(repository, &args)
}

pub fn issue_detail(repository: &str, number: i64) -> Result<IssueDetail, GhError> {
    if number <= 0 {
        return Err(GhError::Failed("Invalid issue number.".into()));
    }
    gh(
        repository,
        &[
            "issue",
            "view",
            &number.to_string(),
            "--json",
            &format!("{FIELDS},body"),
        ],
    )
}

/// Opens a pull request for the checked-out branch, titled and described from its
/// commits (`--fill`). The branch must already be pushed. Returns the PR URL.
pub fn create_pull_request(repository: &str) -> Result<String, GhError> {
    let stdout = gh_text(repository, &["pr", "create", "--fill"], 60_000)?;
    stdout
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| line.starts_with("https://"))
        .map(str::to_owned)
        .ok_or_else(|| GhError::Failed("GitHub CLI did not return a pull request URL.".into()))
}

fn gh<T: DeserializeOwned>(repository: &str, arguments: &[&str]) -> Result<T, GhError> {
    let stdout = gh_text(repository, arguments, 15_000)?;
    serde_json::from_str(&stdout).map_err(|error| {
        GhError::Failed(format!("Could not read the GitHub CLI response: {error}"))
    })
}

fn gh_text(repository: &str, arguments: &[&str], timeout_ms: u64) -> Result<String, GhError> {
    let executable = locate_executable("gh".into(), None, None, vec![]).ok_or(GhError::Missing)?;
    let output = run_command(
        CommandSpec {
            executable,
            arguments: arguments.iter().map(|arg| (*arg).into()).collect(),
            working_directory: Some(repository.into()),
            environment_overrides: HashMap::from([("GH_PROMPT_DISABLED".into(), "1".into())]),
            removed_environment_keys: vec!["GH_REPO".into()],
            stdin: None,
            timeout_ms: Some(timeout_ms),
        },
        None,
    )
    .map_err(|error| GhError::Failed(error.to_string()))?;
    if output.exit_code != 0 {
        let message = output.stderr.trim();
        return Err(GhError::Failed(if message.is_empty() {
            format!("GitHub CLI exited with status {}.", output.exit_code)
        } else {
            message.into()
        }));
    }
    Ok(output.stdout)
}
