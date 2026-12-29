//! Native transcript transfer for the desktop session engine.

use std::{path::Path, sync::Arc, time::SystemTime};

use crate::{
    agents::agent_descriptor,
    domain::AgentKind,
    runtime::{
        command::{CommandSpec, run_command},
        path::locate_executable_in,
    },
    session::lifecycle::SessionRuntimeConfig,
    store::{CorePendingHandoffRecord, CoreSessionRecord},
};

use super::{
    CanonicalEntry, NoImages, ResumeHandle, antigravity::AntigravityCodec, claude::ClaudeCodec,
    codex::CodexCodec, cursor::CursorCodec, opencode::OpenCodeCodec, pair_tool_calls,
};

pub const PROBATION_MS: i64 = 6_000;

/// Pi stays out here and in `DESTINATIONS` until its session tree has a codec.
pub fn can_read(agent: AgentKind) -> bool {
    !matches!(agent, AgentKind::OpenCode | AgentKind::Pi)
}

pub const DESTINATIONS: [AgentKind; 4] = [
    AgentKind::ClaudeCode,
    AgentKind::CodexCli,
    AgentKind::Antigravity,
    AgentKind::OpenCode,
];

pub struct HandoffPlan {
    pub(crate) source: CorePendingHandoffRecord,
    target: AgentKind,
    directory: String,
    entries: Vec<CanonicalEntry>,
}

pub(crate) struct HandoffTranscripts<'a> {
    config: &'a SessionRuntimeConfig,
    home: String,
}

impl<'a> HandoffTranscripts<'a> {
    pub(crate) fn new(config: &'a SessionRuntimeConfig) -> Result<Self, String> {
        let home = config
            .base_environment
            .get("HOME")
            .filter(|home| Path::new(home).is_absolute())
            .ok_or("The agent home directory is unavailable.")?;
        Ok(Self {
            config,
            home: home.clone(),
        })
    }

    pub(crate) fn plan(
        &self,
        session: &CoreSessionRecord,
        target: AgentKind,
        started: Option<SystemTime>,
    ) -> Result<HandoffPlan, String> {
        if !can_read(session.agent) {
            return Err("This agent cannot hand off its conversation.".into());
        }
        if target == session.agent || !DESTINATIONS.contains(&target) {
            return Err("Choose a supported destination agent.".into());
        }
        self.executable(target)?;
        let directory = session.working_directory.clone();
        let id = session
            .agent_session_id
            .clone()
            .or_else(|| {
                // Codex discovery checks both the launch boundary and the recorded workspace.
                (session.agent == AgentKind::CodexCli)
                    .then(|| {
                        self.codex()
                            .discover_session(directory.clone(), started?)
                            .map(|found| found.session_id)
                    })
                    .flatten()
            })
            .ok_or("The agent has not reported its conversation yet.")?;
        validate_id(&id)?;
        let path = self
            .path(session.agent, &id, &directory)
            .ok_or("The source conversation could not be found.")?;
        let (embedded, entries) = match session.agent {
            AgentKind::ClaudeCode => {
                let codec = self.claude();
                (
                    codec.embedded_session_id(path.clone()),
                    codec.read_native(path.clone()),
                )
            }
            AgentKind::CodexCli => {
                let codec = self.codex();
                (
                    codec.embedded_session_id(path.clone()),
                    codec.read_native(path.clone()),
                )
            }
            AgentKind::Antigravity => {
                let codec = self.antigravity();
                (
                    Ok(codec.embedded_session_id(path.clone())),
                    codec.read_native(path.clone()),
                )
            }
            AgentKind::CursorAgent => {
                let codec = self.cursor();
                (
                    Ok(codec.embedded_session_id(path.clone())),
                    codec.read_native(path.clone()),
                )
            }
            AgentKind::OpenCode | AgentKind::Pi => unreachable!("gated by can_read"),
        };
        if !embedded
            .map_err(|error| error.to_string())?
            .is_some_and(|value| value.eq_ignore_ascii_case(&id))
        {
            return Err("The transcript does not match the source conversation ID.".into());
        }
        let mut entries = entries.map_err(|error| error.to_string())?;
        if !entries.iter().any(CanonicalEntry::is_conversational) {
            return Err("The source conversation is empty.".into());
        }
        entries.push(CanonicalEntry::HandoffMarker {
            from: session.agent,
            to: target,
            reason: "Moved in Flotilla".into(),
            timestamp: SystemTime::now(),
        });
        Ok(HandoffPlan {
            source: CorePendingHandoffRecord {
                source_agent: session.agent,
                source_session_id: id,
                source_transcript_path: path,
                source_model: session.model.clone(),
                source_effort: session.effort,
                started_at_unix_ms: 0,
            },
            target,
            directory,
            entries: pair_tool_calls(entries).entries,
        })
    }

    /// What a share carries: the conversation as the agent would resume it
    /// (sliced at the last compaction), and whether slicing dropped anything.
    pub(crate) fn read_for_share(&self, session: &CoreSessionRecord) -> Result<(Vec<CanonicalEntry>, bool), String> {
        if !can_read(session.agent) {
            return Err(format!("{} sessions can't be shared yet.", session.agent.display_name()));
        }
        let directory = &session.working_directory;
        let path = session
            .native_transcript_path
            .clone()
            .or_else(|| {
                let id = session.agent_session_id.as_deref()?;
                validate_id(id).ok()?;
                self.path(session.agent, id, directory)
            })
            .ok_or("The agent has not reported its conversation yet.")?;
        let err = |e: super::TranscriptError| e.to_string();
        let (resumable, native) = match session.agent {
            AgentKind::ClaudeCode => {
                let c = self.claude();
                (c.read_for_resume(path.clone()).map_err(err)?, c.read_native(path).map_err(err)?.len())
            }
            AgentKind::CodexCli => {
                let c = self.codex();
                (c.read_for_resume(path.clone()).map_err(err)?, c.read_native(path).map_err(err)?.len())
            }
            AgentKind::Antigravity => {
                let e = self.antigravity().read_native(path).map_err(err)?;
                let n = e.len();
                (e, n)
            }
            AgentKind::CursorAgent => {
                let e = self.cursor().read_native(path).map_err(err)?;
                let n = e.len();
                (e, n)
            }
            AgentKind::OpenCode | AgentKind::Pi => unreachable!("gated by can_read"),
        };
        let sliced = resumable.len() != native;
        Ok((resumable, sliced))
    }

    pub(crate) fn write(&self, plan: HandoffPlan, id: String) -> Result<ResumeHandle, String> {
        self.write_entries(plan.target, plan.directory, plan.entries, id)
    }

    /// Writes already-paired `entries` as `target`'s native conversation `id`.
    pub(crate) fn write_entries(
        &self,
        target: AgentKind,
        directory: String,
        entries: Vec<CanonicalEntry>,
        id: String,
    ) -> Result<ResumeHandle, String> {
        match target {
            AgentKind::ClaudeCode => {
                let codec = self.claude();
                codec.write_native(codec.sanitize(entries), directory, id)
            }
            AgentKind::CodexCli => {
                let codec = self.codex();
                codec.write_native(codec.sanitize(entries), directory, id)
            }
            AgentKind::Antigravity => {
                let codec = self.antigravity();
                codec.write_native(codec.sanitize(entries), directory, id)
            }
            AgentKind::OpenCode => {
                let codec = self.opencode();
                let mut handle = codec
                    .write_import_payload(codec.sanitize(entries), directory.clone(), id)
                    .map_err(|error| error.to_string())?;
                let result = self.run_open_code(
                    [
                        "import",
                        handle
                            .transcript_path
                            .as_deref()
                            .expect("import payload path"),
                    ],
                    &directory,
                );
                codec.remove_staged(handle.native_session_id.clone());
                if let Err(error) = result {
                    let _ = self.remove(target, &handle.native_session_id, &directory);
                    return Err(error);
                }
                handle.transcript_path = None;
                return Ok(handle);
            }
            AgentKind::CursorAgent => {
                return Err("Cursor requires a native chat store to resume a handoff.".into());
            }
            AgentKind::Pi => return Err("Pi can't receive a handoff yet.".into()),
        }
        .map_err(|error| error.to_string())
    }

    pub(crate) fn remove(&self, agent: AgentKind, id: &str, directory: &str) -> Result<(), String> {
        validate_id(id)?;
        let path = self.path(agent, id, directory);
        match agent {
            AgentKind::ClaudeCode => self
                .claude()
                .remove_native_state(id.into(), directory.into()),
            AgentKind::CodexCli => self
                .codex()
                .remove_native_state(id.into(), directory.into()),
            AgentKind::Antigravity => self
                .antigravity()
                .remove_native_state(id.into(), directory.into()),
            AgentKind::CursorAgent => self
                .cursor()
                .remove_native_state(id.into(), directory.into()),
            AgentKind::OpenCode => return self.run_open_code(["session", "delete", id], directory),
            // No handoff writes Pi conversations, so any that exists is the user's own.
            AgentKind::Pi => return Err("Flotilla doesn't remove Pi conversations.".into()),
        }
        if let Some(path) = path {
            if Path::new(&path)
                .try_exists()
                .map_err(|error| error.to_string())?
            {
                return Err(format!(
                    "Could not remove the {} conversation.",
                    agent.display_name()
                ));
            }
        }
        Ok(())
    }

    fn path(&self, agent: AgentKind, id: &str, directory: &str) -> Option<String> {
        match agent {
            AgentKind::ClaudeCode => self.claude().transcript_path(id.into(), directory.into()),
            AgentKind::CodexCli => self.codex().transcript_path(id.into(), directory.into()),
            AgentKind::Antigravity => self
                .antigravity()
                .transcript_path(id.into(), directory.into()),
            AgentKind::CursorAgent => self.cursor().transcript_path(id.into(), directory.into()),
            AgentKind::OpenCode | AgentKind::Pi => None,
        }
    }

    fn executable(&self, agent: AgentKind) -> Result<String, String> {
        let descriptor = agent_descriptor(agent);
        let executable = self
            .config
            .settings
            .agent_overrides
            .paths
            .get(agent.case_name())
            .filter(|value| !value.is_empty())
            .unwrap_or(&descriptor.binary_name);
        let path = self
            .config
            .base_environment
            .get("PATH")
            .map(String::as_str)
            .unwrap_or_default();
        locate_executable_in(executable, path, &self.home, &[])
            .ok_or_else(|| format!("{} executable not found.", agent.display_name()))
    }

    fn run_open_code<const N: usize>(
        &self,
        arguments: [&str; N],
        directory: &str,
    ) -> Result<(), String> {
        let output = run_command(
            CommandSpec {
                executable: self.executable(AgentKind::OpenCode)?,
                arguments: arguments.into_iter().map(str::to_owned).collect(),
                working_directory: Some(directory.into()),
                environment_overrides: self.config.base_environment.clone(),
                removed_environment_keys: Vec::new(),
                stdin: None,
                timeout_ms: Some(15_000),
            },
            None,
        )
        .map_err(|error| error.to_string())?;
        if output.exit_code == 0 {
            Ok(())
        } else {
            // CLI output can contain private transcript content.
            Err(format!(
                "OpenCode {} failed (exit {}).",
                arguments[0], output.exit_code
            ))
        }
    }

    fn claude(&self) -> Arc<ClaudeCodec> {
        ClaudeCodec::new(
            self.home.clone(),
            "2.1.291".into(),
            "default".into(),
            None,
            Arc::new(NoImages),
        )
    }

    fn codex(&self) -> Arc<CodexCodec> {
        CodexCodec::new(
            self.home.clone(),
            "0.125.0".into(),
            "openai".into(),
            "gpt-5-codex".into(),
            None,
            Arc::new(NoImages),
        )
    }

    fn antigravity(&self) -> Arc<AntigravityCodec> {
        let brain = Path::new(&self.home).join(".gemini/antigravity-cli/brain");
        AntigravityCodec::new(brain.to_string_lossy().into_owned(), None)
    }

    fn cursor(&self) -> Arc<CursorCodec> {
        CursorCodec::new(self.home.clone(), None, Arc::new(NoImages))
    }

    fn opencode(&self) -> Arc<OpenCodeCodec> {
        let staging = Path::new(&self.config.support_dir).join("handoff");
        OpenCodeCodec::new(
            staging.to_string_lossy().into_owned(),
            "openai".into(),
            "gpt-5".into(),
            "build".into(),
            "1.18.34".into(),
            None,
        )
    }
}

fn validate_id(id: &str) -> Result<(), String> {
    // All supported native IDs are single path components.
    if id.is_empty()
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err("The native conversation ID is invalid.".into());
    }
    Ok(())
}
