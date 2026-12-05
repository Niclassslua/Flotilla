use super::*;
use crate::transcript::handoff::{HandoffTranscripts, PROBATION_MS};

pub(super) const DESTINATION_MARKER: &str = "FLOTILLA_HANDOFF_DESTINATION";

impl SessionEngine {
    pub(crate) fn handoff_session(&mut self, id: &str, agent: AgentKind) -> Vec<LifecycleEvent> {
        let Some(session) = self.session(id).cloned() else {
            return vec![failure(id, "Session does not exist.")];
        };
        if session.pending_handoff.is_some() {
            return self.handoff_in_progress(id);
        }
        if session.is_unreadable || !matches!(self.panes.get(id), Some(PaneState::Live)) {
            return vec![failure(id, "Handoff requires a live session.")];
        }
        let live = self.handoff_tmux().is_some_and(|(exe, cfg)| {
            matches!(
                probe_pane(exe, cfg, &tmux_session_name(id.into())),
                Some(PaneState::Live)
            )
        });
        if !live {
            return vec![failure(id, "The session pane is no longer live.")];
        }
        let started = self
            .launch_started_ms
            .get(id)
            .copied()
            .map(system_time_from_unix_ms);
        let prepared = (|| {
            let codecs = HandoffTranscripts::new(&self.config)?;
            let plan = codecs.plan(&session, agent, started)?;
            let source = plan.source.clone();
            let handle = codecs.write(plan, Uuid::new_v4().to_string())?;
            Ok::<_, String>((source, handle))
        })();
        let (mut source, handle) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return vec![failure(id, error)],
        };

        source.started_at_unix_ms = now_unix_ms();
        let mut destination = session.clone();
        destination.agent = agent;
        destination.model = None;
        destination.effort = None;
        destination.agent_session_id = Some(handle.native_session_id.clone());
        destination.native_transcript_path = handle.transcript_path;
        destination.pending_handoff = Some(source);

        let mut events = self.save_session(destination);
        if failed(&events) {
            events.extend(self.cleanup_handoff(
                id,
                agent,
                &handle.native_session_id,
                &session.working_directory,
            ));
            return events;
        }
        let stop = self.stop_pane(id, true);
        let stop_failed = failed(&stop);
        events.extend(stop);
        if stop_failed {
            // A restart or the next poll can distinguish the old pane from the destination.
            return events;
        }
        self.trackers
            .insert(id.into(), SessionStatusTracker::new(true));
        let launch = self.launch_session(id, 120, 40, false, false, true);
        let launch_failed = failed(&launch);
        events.extend(launch);
        if launch_failed {
            events.extend(self.poll_handoff(id));
        } else {
            self.mark_handoff_working(id, &mut events);
        }
        events
    }

    pub(crate) fn has_pending_handoffs(&self) -> bool {
        self.sessions
            .values()
            .any(|session| session.pending_handoff.is_some() && !session.is_unreadable)
    }

    pub(crate) fn poll_handoffs(&mut self) -> Vec<LifecycleEvent> {
        let ids: Vec<_> = self
            .sessions
            .values()
            .filter(|session| session.pending_handoff.is_some() && !session.is_unreadable)
            .map(|session| session.id.clone())
            .collect();
        ids.into_iter()
            .flat_map(|id| self.poll_handoff(&id))
            .collect()
    }

    pub(super) fn poll_handoff(&mut self, id: &str) -> Vec<LifecycleEvent> {
        let Some(session) = self.session(id) else {
            return Vec::new();
        };
        let Some(source) = session.pending_handoff.as_ref() else {
            return Vec::new();
        };
        let Some((exe, cfg)) = self.handoff_tmux() else {
            return Vec::new();
        };
        let name = tmux_session_name(id.into());
        let Some(state) = probe_pane(exe, cfg, &name) else {
            return Vec::new();
        };
        if matches!(state, PaneState::Exited(None)) {
            return self.rollback_handoff(id, false, "The destination pane is missing.");
        }
        let Some(is_destination) = self.pane_is_destination(id, session) else {
            return Vec::new();
        };
        if !is_destination {
            return self.rollback_handoff(
                id,
                matches!(state, PaneState::Live),
                "The destination did not start.",
            );
        }
        match state {
            PaneState::Live => {
                let elapsed = now_unix_ms().saturating_sub(source.started_at_unix_ms);
                let mut events = if self.panes.contains_key(id) {
                    self.poll_hooks(id)
                } else {
                    self.reattach_live_session(id)
                };
                if elapsed >= PROBATION_MS {
                    events.extend(self.finalize_handoff(id));
                }
                events
            }
            PaneState::Exited(exit) => {
                let code = match exit {
                    Some(TmuxPaneExit::Status { code }) => code,
                    _ => 1,
                };
                self.handle_process_exit_with_details(id, code, None, exit)
            }
        }
    }

    pub(super) fn finalize_handoff(&mut self, id: &str) -> Vec<LifecycleEvent> {
        let Some(mut session) = self.session(id).cloned() else {
            return Vec::new();
        };
        let Some(source) = session.pending_handoff.take() else {
            return Vec::new();
        };
        // Commit the destination before releasing the source. Recovery must never resume
        // a source that we have already removed.
        let saved = self.save_session(session.clone());
        if failed(&saved) {
            return saved;
        }
        self.pending_resume_attempt.remove(id);
        let mut events = vec![LifecycleEvent::MetadataUpdated {
            session_id: id.into(),
            agent_session_id: session.agent_session_id,
            title: session.title,
        }];
        events.extend(self.cleanup_handoff(
            id,
            source.source_agent,
            &source.source_session_id,
            &session.working_directory,
        ));
        events
    }

    pub(super) fn rollback_handoff(
        &mut self,
        id: &str,
        source_live: bool,
        reason: &str,
    ) -> Vec<LifecycleEvent> {
        let Some(mut session) = self.session(id).cloned() else {
            return Vec::new();
        };
        let Some(source) = session.pending_handoff.take() else {
            return Vec::new();
        };
        let destination_agent = session.agent;
        let destination_id = session.agent_session_id.take();
        if !source_live {
            let Some((exe, cfg)) = self.handoff_tmux() else {
                return vec![failure(id, "tmux is unavailable.")];
            };
            if !tmux_kill_session(exe.into(), cfg.clone(), tmux_session_name(id.into())) {
                return vec![failure(
                    id,
                    "Could not stop the destination pane. The original conversation was kept.",
                )];
            }
            self.panes.remove(id);
            self.clear_run(id);
        }
        session.agent = source.source_agent;
        session.agent_session_id = Some(source.source_session_id);
        session.native_transcript_path = Some(source.source_transcript_path);
        session.model = source.source_model;
        session.effort = source.source_effort;
        let directory = session.working_directory.clone();
        let mut events = self.save_session(session);
        if failed(&events) {
            return events;
        }
        let launch = if source_live {
            self.reattach_live_session(id)
        } else {
            self.trackers
                .insert(id.into(), SessionStatusTracker::new(true));
            let events = self.launch_session(id, 120, 40, false, false, true);
            self.pending_resume_attempt.remove(id);
            events
        };
        if failed(&launch) {
            events.push(failure(
                id,
                format!(
                    "{reason} The original conversation was saved and can be resumed with Restart."
                ),
            ));
            events.push(self.transition_direct(id, SessionStatus::Crashed));
        } else {
            events.push(failure(
                id,
                format!("{reason} Returned to the original agent."),
            ));
            if !source_live {
                self.mark_handoff_working(id, &mut events);
            }
        }
        events.extend(launch);
        if let Some(destination_id) = destination_id {
            events.extend(self.cleanup_handoff(id, destination_agent, &destination_id, &directory));
        }
        events
    }

    fn mark_handoff_working(&mut self, id: &str, events: &mut Vec<LifecycleEvent>) {
        if self
            .session(id)
            .is_some_and(|session| session.status != Some(SessionStatus::Working))
        {
            events.push(self.transition_direct(id, SessionStatus::Working));
        }
    }

    pub(super) fn handoff_in_progress(&self, id: &str) -> Vec<LifecycleEvent> {
        vec![failure(id, "Wait for the handoff to finish.")]
    }

    fn handoff_tmux(&self) -> Option<(&str, &TmuxConfig)> {
        Some((
            self.config.tmux_executable.as_deref()?,
            self.config.tmux.as_ref()?,
        ))
    }

    fn pane_is_destination(&self, id: &str, session: &CoreSessionRecord) -> Option<bool> {
        let (exe, cfg) = self.handoff_tmux()?;
        let name = tmux_session_name(id.into());
        let target = format!("={name}");
        let result = run_tmux(
            exe,
            cfg,
            &["show-environment", "-t", &target, DESTINATION_MARKER],
            None,
            1_000,
            None,
        )
        .ok()?;
        if result.exit_code == 0 {
            return Some(
                result
                    .stdout
                    .trim()
                    .strip_prefix(&format!("{DESTINATION_MARKER}="))
                    .is_some_and(|marker| Some(marker) == session.agent_session_id.as_deref()),
            );
        }
        result
            .stderr
            .trim()
            .starts_with("unknown variable:")
            .then_some(false)
    }

    fn cleanup_handoff(
        &self,
        id: &str,
        agent: AgentKind,
        native_id: &str,
        directory: &str,
    ) -> Vec<LifecycleEvent> {
        match HandoffTranscripts::new(&self.config)
            .and_then(|codecs| codecs.remove(agent, native_id, directory))
        {
            Ok(()) => Vec::new(),
            Err(error) => vec![failure(id, error)],
        }
    }
}

fn failed(events: &[LifecycleEvent]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, LifecycleEvent::OperationFailed { .. }))
}

fn failure(id: &str, message: impl Into<String>) -> LifecycleEvent {
    LifecycleEvent::OperationFailed {
        operation: "handoff_session".into(),
        session_id: Some(id.into()),
        message: message.into(),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::{
        runtime::tmux::TmuxServerLifetime,
        transcript::{CanonicalEntry, NoImages, claude::ClaudeCodec, codex::CodexCodec},
    };
    use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, sync::Arc, thread, time::Instant};

    struct Sandbox {
        root: PathBuf,
        tmux: TmuxConfig,
    }
    impl Sandbox {
        fn new() -> Self {
            let root = std::env::temp_dir()
                .join(format!("fho-{}", &Uuid::new_v4().simple().to_string()[..8]));
            fs::create_dir(&root).unwrap();
            let tmux = TmuxConfig {
                socket_name: "test".into(),
                support_dir: root.to_string_lossy().into_owned(),
                lifetime: TmuxServerLifetime::Daemon,
                fallback_if_unavailable: false,
                tmux_tmp_dir: Some(root.to_string_lossy().into_owned()),
            };
            Self { root, tmux }
        }
        fn agent(&self, name: &str, body: &str) -> String {
            let path = self.root.join(name);
            fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
            path.to_string_lossy().into_owned()
        }
    }
    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = run_tmux("tmux", &self.tmux, &["kill-server"], None, 1_000, None);
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    const ECHO_RESUME: &str = r#"
while [ "$#" -gt 1 ]; do
  case "$1" in
    --resume|resume) printf 'resume %s\n' "$2"; break ;;
  esac
  shift
done
exec sleep 45
"#;

    fn verify_handoff(destination_script: &str, succeeds: bool) {
        let sandbox = Sandbox::new();
        let working_directory = sandbox.root.to_string_lossy().into_owned();
        let mut config = SessionRuntimeConfig::memory_default(&sandbox.root);
        config.db_path = sandbox
            .root
            .join("db.sqlite")
            .to_string_lossy()
            .into_owned();
        config.tmux = Some(sandbox.tmux.clone());
        config.tmux_executable = Some("tmux".into());
        config
            .base_environment
            .insert("HOME".into(), working_directory.clone());
        config.settings.agent_overrides.paths.extend([
            ("claudeCode".into(), sandbox.agent("claude", ECHO_RESUME)),
            (
                "codexCLI".into(),
                sandbox.agent("codex", destination_script),
            ),
        ]);
        let mut engine = SessionEngine::open(config.clone()).unwrap();
        let id = Uuid::new_v4().to_string();
        let events = engine.create_session(CreateSessionInput {
            id: Some(id.clone()),
            title: "Keep title".into(),
            goal: "Keep goal".into(),
            agent: AgentKind::ClaudeCode,
            model: Some("sonnet".into()),
            effort: Some(AgentEffort::High),
            project_id: None,
            working_directory: working_directory.clone(),
            use_new_worktree: false,
            branch_name: None,
            starting_mode: SessionMode::Act,
            auto_start: true,
        });
        assert!(!failed(&events), "{events:?}");
        let source_id = engine
            .session(&id)
            .unwrap()
            .agent_session_id
            .clone()
            .unwrap();
        let source = ClaudeCodec::new(
            working_directory.clone(),
            "2.1.291".into(),
            "default".into(),
            None,
            Arc::new(NoImages),
        );
        let source_path = source
            .write_native(
                vec![CanonicalEntry::UserMessage {
                    text: "Remember the yellow submarine".into(),
                    timestamp: SystemTime::now(),
                }],
                working_directory.clone(),
                source_id.clone(),
            )
            .unwrap()
            .transcript_path
            .unwrap();

        let events = engine.handoff_session(&id, AgentKind::CodexCli);
        assert!(!failed(&events), "{events:?}");
        assert!(
            Path::new(&source_path).is_file(),
            "source must survive probation"
        );
        let probation = engine.session(&id).unwrap();
        assert_eq!(probation.agent, AgentKind::CodexCli);
        assert_eq!(probation.model, None);
        let destination_id = probation.agent_session_id.clone().unwrap();
        let destination_path = probation.native_transcript_path.clone().unwrap();
        let codec = CodexCodec::new(
            working_directory,
            "0.125.0".into(),
            "openai".into(),
            "gpt-5-codex".into(),
            None,
            Arc::new(NoImages),
        );
        assert!(codec.read_native(destination_path.clone()).unwrap().iter().any(|entry| matches!(entry,
            CanonicalEntry::UserMessage { text, .. } if text == "Remember the yellow submarine"
        )));
        drop(engine);

        // Recover from the saved probation record with the original tmux server still up.
        let mut engine = SessionEngine::open(config).unwrap();
        assert!(engine.session(&id).unwrap().pending_handoff.is_some());
        let startup = engine.restore_existing_panes();
        let deadline = Instant::now() + Duration::from_secs(10);
        while engine.session(&id).unwrap().pending_handoff.is_some() {
            assert!(Instant::now() < deadline, "probation did not settle");
            thread::sleep(Duration::from_millis(50));
            engine.poll_handoffs();
        }
        let session = engine.session(&id).unwrap();
        assert_eq!(session.id, id);
        assert_eq!(session.title, "Keep title");
        assert_eq!(session.status, Some(SessionStatus::Working));
        let name = tmux_session_name(id);
        let expected_id = if succeeds {
            &destination_id
        } else {
            &source_id
        };
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let output = tmux_capture_pane("tmux".into(), sandbox.tmux.clone(), name.clone())
                .unwrap_or_default();
            if output.contains("resume") && output.contains(expected_id) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "the active agent must resume, got {output:?}; {startup:?}"
            );
            thread::sleep(Duration::from_millis(25));
        }
        if succeeds {
            assert_eq!(session.agent, AgentKind::CodexCli);
            assert!(!Path::new(&source_path).exists());
            assert!(Path::new(&destination_path).is_file());
        } else {
            assert_eq!(session.agent, AgentKind::ClaudeCode);
            assert_eq!(
                session.agent_session_id.as_deref(),
                Some(source_id.as_str())
            );
            assert_eq!(session.model.as_deref(), Some("sonnet"));
            assert_eq!(session.effort, Some(AgentEffort::High));
            assert!(Path::new(&source_path).is_file());
            assert!(!Path::new(&destination_path).exists());
        }
    }

    #[test]
    fn surviving_destination_resumes_transcoded_conversation_and_releases_source_after_reopen() {
        verify_handoff(ECHO_RESUME, true);
    }

    #[test]
    fn failed_destination_restores_source_conversation_and_model_after_reopen() {
        verify_handoff("exit 7", false);
    }
}
