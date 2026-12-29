use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc, Weak,
    },
    thread,
    time::Duration,
};

use flotilla_companion::host::{self as companion, Host};
use flotilla_core::{
    agents::all_agent_descriptors,
    core::{Command, Core, CoreEvent, Event, EventSink},
    domain::{AgentKind, SessionStatus},
    runtime::{
        path::locate_executable_in,
        tmux::{TmuxConfig, TmuxServerLifetime},
    },
    session::lifecycle::{CreateSessionInput, SessionRuntimeConfig},
    settings::{load_settings_file, save_settings_file, CoreAppSettings},
    store::{CoreIssueLinkRecord, CoreProjectRecord, CoreSessionRecord},
};

pub enum Request {
    Create(CreateSessionInput),
    CreateLinked(CreateSessionInput, CoreIssueLinkRecord),
    Reattach {
        id: String,
    },
    Restart {
        id: String,
        fresh: bool,
    },
    Delete {
        id: String,
        remove_worktree: bool,
        delete_branch: bool,
    },
    Capture {
        id: String,
    },
    Rename(CoreSessionRecord),
    Transition {
        id: String,
        to: SessionStatus,
    },
    DeliverCiFix {
        id: String,
        text: String,
    },
    DeliverReview {
        id: String,
        text: String,
    },
    ImportProject {
        path: String,
    },
    ImportWorkspace { path: String },
    SaveProjectIdentity { id: String, icon: Option<flotilla_core::store::CoreProjectIcon>, accent_color: Option<String> },
    Handoff {
        id: String,
        agent: AgentKind,
    },
    SaveSettings(CoreAppSettings),
    /// Records a published or removed share on the session, and a declined
    /// share prompt. `dismissed_pr: None` leaves the stored value alone.
    SaveShare {
        id: String,
        share: Option<flotilla_core::store::CoreSessionShareRecord>,
        dismissed_pr: Option<i64>,
    },
    SetCollaborative { project_id: String, value: bool },
    /// Saves a taken-over session and resumes it without re-sending the goal.
    StartShared(CoreSessionRecord),
    /// Asked for by a paired phone, which waits for the reply.
    Companion(companion::Action, Sender<Result<Option<String>, String>>),
}

#[derive(Debug)]
pub enum Action {
    Create,
    ImportProject,
    ImportWorkspace,
    SaveProjectIdentity,
    Reattach,
    Restart,
    Delete,
    Capture,
    Rename,
    Transition,
    DeliverCiFix(String),
    DeliverReview,
    Handoff,
    SaveSettings,
    SaveShare,
    StartShared,
}

pub enum Update {
    Catalog {
        projects: Vec<CoreProjectRecord>,
        agents: Vec<AgentKind>,
    },
    Ready {
        sessions: Vec<CoreSessionRecord>,
        live: HashSet<String>,
    },
    Fatal(String),
    Settings {
        values: CoreAppSettings,
        error: Option<String>,
    },
    Batch {
        action: Option<Action>,
        events: Vec<Event>,
        sessions: Vec<CoreSessionRecord>,
        live: HashSet<String>,
    },
}

pub struct SessionService {
    requests: Sender<Request>,
    pub updates: Receiver<Update>,
    pub tmux: TmuxConfig,
    pub tmux_executable: String,
    /// The iPhone link. `None` for fixtures.
    pub companion: Option<Arc<Host>>,
}

struct Events(Sender<CoreEvent>);
impl EventSink for Events {
    fn on_event(&self, event: CoreEvent) {
        let _ = self.0.send(event);
    }
}

/// The core's sharing service over this profile's data directory.
pub fn share_service() -> std::sync::Arc<flotilla_core::share::service::ShareService> {
    flotilla_core::share::service::ShareService::new(profile_config().support_dir, std::env::vars().collect(), None, None)
}

fn profile_config() -> SessionRuntimeConfig {
    let root = std::env::var_os("FLOTILLA_RUNE_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
                })
                .join("flotilla-rune")
        });
    let mut config = SessionRuntimeConfig::memory_default(&root);
    config.db_path = root.join("sessions.sqlite").to_string_lossy().into_owned();
    config.tmux = Some(TmuxConfig {
        socket_name: std::env::var("FLOTILLA_RUNE_TMUX_SOCKET")
            .unwrap_or_else(|_| "flotilla-rune".into()),
        support_dir: root.to_string_lossy().into_owned(),
        lifetime: TmuxServerLifetime::Daemon,
        fallback_if_unavailable: false,
        tmux_tmp_dir: std::env::var("TMUX_TMPDIR").ok(),
    });
    config.tmux_executable = Some("tmux".into());
    config.host_bundle_identifier = None;
    config.settings.git.show_ci_before_session_commits = flotilla_core::settings::load_settings_file(
        root.join("settings.json").to_string_lossy().into_owned(),
        config.settings.worktree_base_directory.clone(),
    )
    .settings
    .git
    .show_ci_before_session_commits;
    config
}

impl SessionService {
    pub fn fixture(fleet: flotilla_core::present::fixture::FixtureFleet) -> Self {
        let (requests, _) = mpsc::channel();
        let (sender, updates) = mpsc::channel();
        let _ = sender.send(Update::Catalog {
            projects: fleet.projects,
            agents: Vec::new(),
        });
        let _ = sender.send(Update::Ready {
            sessions: fleet.sessions,
            live: HashSet::new(),
        });
        let config = profile_config();
        Self {
            requests,
            updates,
            tmux: config.tmux.unwrap(),
            tmux_executable: config.tmux_executable.unwrap(),
            companion: None,
        }
    }

    pub fn start() -> Self {
        Self::start_with_config(profile_config())
    }

    pub fn start_with_config(config: SessionRuntimeConfig) -> Self {
        let tmux = config.tmux.clone().unwrap_or_else(|| TmuxConfig {
            socket_name: "flotilla-rune".into(),
            support_dir: config.support_dir.clone(),
            lifetime: TmuxServerLifetime::Daemon,
            fallback_if_unavailable: false,
            tmux_tmp_dir: None,
        });
        let tmux_executable = config
            .tmux_executable
            .clone()
            .unwrap_or_else(|| "tmux".into());
        let (request_tx, request_rx) = mpsc::channel();
        let (update_tx, update_rx) = mpsc::channel();
        let companion = companion_host(&config, &tmux, &tmux_executable, request_tx.clone());
        // Weak, because the host's requests keep the worker's channel open.
        let link = Arc::downgrade(&companion);
        thread::Builder::new()
            .name("rune-session-worker".into())
            .spawn(move || {
                if let Err(error) = run(config, request_rx, &update_tx, &link) {
                    let _ = update_tx.send(Update::Fatal(error));
                }
            })
            .expect("spawn Rune session worker");
        Self {
            requests: request_tx,
            updates: update_rx,
            tmux,
            tmux_executable,
            companion: Some(companion),
        }
    }

    pub fn send(&self, request: Request) -> Result<(), String> {
        self.requests
            .send(request)
            .map_err(|_| "Session worker is unavailable".into())
    }
}

fn companion_host(
    config: &SessionRuntimeConfig,
    tmux: &TmuxConfig,
    tmux_executable: &str,
    requests: Sender<Request>,
) -> Arc<Host> {
    let home = config.base_environment.get("HOME").cloned().or_else(|| std::env::var("HOME").ok());
    Host::new(companion::Config {
        support: config.support_dir.clone().into(),
        home: home.unwrap_or_default().into(),
        tmux: tmux.clone(),
        tmux_executable: tmux_executable.into(),
        accent: format!("#{:06X}", flotilla_rune_mvp::theme::colors::dark::accent::OCEAN),
        runtimes: config.companion_runtimes.clone(),
        perform: Box::new(move |action| {
            let (reply, done) = mpsc::channel();
            let gone = || "Flotilla is shutting down.".to_owned();
            requests.send(Request::Companion(action, reply)).map_err(|_| gone())?;
            done.recv().map_err(|_| gone())?
        }),
    })
}

/// Carries out a phone's request. A failure goes back to the phone, not into
/// this window's status line.
fn perform(
    action: companion::Action,
    settings: &CoreAppSettings,
    agents: &[AgentKind],
    execute: &mut impl FnMut(Command) -> Result<Vec<Event>, String>,
) -> Result<(Vec<Event>, Result<Option<String>, String>), String> {
    let delete = matches!(action, companion::Action::Delete { .. });
    let mut events = match action {
        companion::Action::Create(input) => create(input, None, agents, execute)?.1,
        companion::Action::Handoff { id, agent } => execute(Command::HandoffSession { session_id: id, agent })?,
        companion::Action::Restart { id } => execute(Command::RestartSession { session_id: id, fresh: false })?,
        companion::Action::Deliver { id, text } => execute(Command::DeliverMessage { session_id: id, text })?,
        companion::Action::Delete { id, remove_worktree } => execute(Command::DeleteSession {
            session_id: id,
            remove_worktree: Some(remove_worktree),
            delete_branch: Some(remove_worktree && settings.git.delete_branch_with_worktree),
        })?,
    };
    let created = events.iter().find_map(|event| match event {
        Event::SessionCreated { session } => Some(session.id.clone()),
        _ => None,
    });
    let deleted = events.iter().any(|event| matches!(event, Event::SessionDeleted { .. }));
    let error = events.iter().find_map(|event| match event {
        Event::OperationFailed { message, .. } => Some(message.clone()),
        Event::RestoreRetryFreshRecommended { .. } => {
            Some("The saved agent conversation was not found. Restart it fresh on the computer.".into())
        }
        _ => None,
    });
    // A session that was created or deleted counts, whatever failed after it.
    let result = match error {
        Some(error) if created.is_none() && !(delete && deleted) => Err(error),
        _ => Ok(created),
    };
    if result.is_err() {
        events.retain(|event| !matches!(event, Event::OperationFailed { .. } | Event::RestoreRetryFreshRecommended { .. }));
    }
    Ok((events, result))
}

/// Installed and switched on, which is what a phone may start.
fn companion_agents(agents: &[AgentKind], settings: &CoreAppSettings) -> Vec<AgentKind> {
    let enabled = flotilla_core::onboarding::enabled_agents(&settings.session_defaults);
    agents.iter().copied().filter(|agent| enabled.contains(agent)).collect()
}

fn run(
    config: SessionRuntimeConfig,
    requests: Receiver<Request>,
    updates: &Sender<Update>,
    companion: &Weak<Host>,
) -> Result<(), String> {
    std::fs::create_dir_all(&config.support_dir)
        .map_err(|error| format!("Cannot create {}: {error}", config.support_dir))?;
    let env = |name| {
        config
            .base_environment
            .get(name)
            .cloned()
            .or_else(|| std::env::var(name).ok())
            .unwrap_or_default()
    };
    let (path, home) = (env("PATH"), env("HOME"));
    let settings_path = PathBuf::from(&config.support_dir)
        .join("settings.json")
        .to_string_lossy()
        .into_owned();
    let mut config = config;
    let loaded = load_settings_file(settings_path.clone(), config.default_worktree_dir.clone());
    if !matches!(std::fs::metadata(&settings_path), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    {
        config.settings = loaded.settings;
    }
    config.default_worktree_dir = config.settings.worktree_base_directory.clone();
    let available_agents = |settings: &CoreAppSettings| {
        all_agent_descriptors()
            .into_iter()
            .filter_map(|descriptor| {
                let exe = settings
                    .agent_overrides
                    .paths
                    .get(&descriptor.settings_key)
                    .filter(|value| !value.is_empty())
                    .unwrap_or(&descriptor.binary_name);
                locate_executable_in(exe, &path, &home, &[]).map(|_| descriptor.kind)
            })
            .collect::<Vec<_>>()
    };
    let mut agents = available_agents(&config.settings);
    let initial_settings = config.settings.clone();
    let mut current_settings = initial_settings.clone();
    let (events_tx, events_rx) = mpsc::channel();
    let core = Core::with_runtime_config(config, Arc::new(Events(events_tx)))
        .map_err(|error| format!("Cannot open session storage: {error}"))?;
    let mut live = HashSet::new();
    let mut execute = |command| -> Result<Vec<Event>, String> {
        let mut events = Vec::new();
        if !core.send_tracked("rune".into(), command) {
            return Err("Core worker is unavailable".into());
        }
        loop {
            let item = events_rx
                .recv()
                .map_err(|_| "Core event stream disconnected".to_owned())?;
            if matches!(item.event, Event::CommandCompleted { .. }) {
                break;
            }
            events.push(item.event);
        }
        Ok(events)
    };
    let startup = execute(Command::RestoreExistingPanes)?;
    apply_live(&mut live, &startup);
    let fleet = core.fleet_snapshot().map_err(|error| error.to_string())?;
    if let Some(host) = companion.upgrade() {
        host.update(|world| {
            world.sessions = fleet.sessions.clone();
            world.projects = fleet.projects.clone();
            world.live = live.clone();
            world.agents = companion_agents(&agents, &current_settings);
            world.subscription = Some(current_settings.open_code_subscription);
        });
    }
    if updates
        .send(Update::Settings {
            values: initial_settings,
            error: (!loaded.decoded_ok)
                .then(|| "Settings could not be read. The existing file was kept.".into()),
        })
        .is_err()
    {
        return Ok(());
    }
    if updates
        .send(Update::Catalog {
            projects: fleet.projects,
            agents: agents.clone(),
        })
        .is_err()
        || updates
            .send(Update::Ready {
                sessions: fleet.sessions,
                live: live.clone(),
            })
            .is_err()
    {
        return Ok(());
    }

    if !startup.is_empty() {
        let sessions = core
            .sessions_snapshot()
            .map_err(|error| error.to_string())?;
        let _ = updates.send(Update::Batch {
            action: None,
            events: startup,
            sessions,
            live: live.clone(),
        });
    }
    core.send(Command::EnablePolling { home: home.clone() });
    loop {
        let mut replies = Vec::new();
        let (action, events) = match requests.recv_timeout(Duration::from_millis(100)) {
            Ok(Request::SaveSettings(settings)) => {
                let events = match save_settings_file(settings_path.clone(), settings.clone()) {
                    Ok(()) => {
                        let events = execute(Command::UpdateSettings {
                            settings: settings.clone(),
                        })?;
                        agents = available_agents(&settings);
                        current_settings = settings.clone();
                        let projects = core
                            .fleet_snapshot()
                            .map_err(|error| error.to_string())?
                            .projects;
                        let _ = updates.send(Update::Catalog {
                            projects,
                            agents: agents.clone(),
                        });
                        let _ = updates.send(Update::Settings {
                            values: settings,
                            error: None,
                        });
                        events
                    }
                    Err(error) => vec![Event::OperationFailed {
                        operation: "save_settings".into(),
                        session_id: None,
                        message: error.to_string(),
                    }],
                };
                (Some(Action::SaveSettings), events)
            }
            Ok(Request::Rename(session)) => {
                let mut events = Vec::new();
                if let Some(mut current) = core
                    .session_snapshot(session.id)
                    .map_err(|error| error.to_string())?
                {
                    if current.pending_handoff.is_none() {
                        current.title = session.title;
                        events = execute(Command::SaveSession { session: current })?;
                    }
                }
                (Some(Action::Rename), events)
            }
            Ok(Request::ImportProject { path }) => {
                let fleet = core.fleet_snapshot().map_err(|error| error.to_string())?;
                let events = match import_project(&path, &fleet.projects) {
                    Ok(project) => execute(Command::SaveProject { project })?,
                    Err(message) => vec![Event::OperationFailed {
                        operation: "import_project".into(),
                        session_id: None,
                        message,
                    }],
                };
                (Some(Action::ImportProject), events)
            }
            Ok(Request::ImportWorkspace { path }) => {
                let mut projects = core.fleet_snapshot().map_err(|error| error.to_string())?.projects;
                let mut events = Vec::new();
                match workspace_projects(&path) {
                    Ok(paths) => {
                        for path in paths {
                            let path = path.to_string_lossy();
                            let Ok(project) = import_project(&path, &projects) else { continue };
                            let saved = execute(Command::SaveProject { project: project.clone() })?;
                            if saved.iter().any(|event| matches!(event, Event::ProjectSaved { project: row } if row.id == project.id)) {
                                projects.push(project);
                            }
                            events.extend(saved);
                        }
                        if events.is_empty() {
                            events.push(project_error("import_workspace", "No new Git projects found in that folder.".into()));
                        }
                    }
                    Err(message) => events.push(project_error("import_workspace", message)),
                }
                (Some(Action::ImportWorkspace), events)
            }
            Ok(Request::SaveShare { id, share, dismissed_pr }) => {
                let mut events = Vec::new();
                if let Some(mut current) = core.session_snapshot(id).map_err(|error| error.to_string())? {
                    current.share = share;
                    if dismissed_pr.is_some() {
                        current.share_prompt_dismissed_pr = dismissed_pr;
                    }
                    events = execute(Command::SaveSession { session: current })?;
                }
                (Some(Action::SaveShare), events)
            }
            Ok(Request::SetCollaborative { project_id, value }) => {
                let fleet = core.fleet_snapshot().map_err(|error| error.to_string())?;
                let events = match fleet.projects.into_iter().find(|row| row.id == project_id) {
                    Some(mut project) => {
                        project.is_collaborative = value;
                        execute(Command::SaveProject { project })?
                    }
                    None => vec![project_error("set_collaborative", "This project is no longer available.".into())],
                };
                (Some(Action::SaveProjectIdentity), events)
            }
            Ok(Request::StartShared(session)) => {
                let id = session.id.clone();
                let mut events = execute(Command::SaveSession { session })?;
                events.extend(execute(Command::StartSession {
                    session_id: id,
                    cols: 120,
                    rows: 40,
                    reattaching: false,
                    deliver_goal: false,
                })?);
                (Some(Action::StartShared), events)
            }
            Ok(Request::SaveProjectIdentity { id, icon, accent_color }) => {
                let fleet = core.fleet_snapshot().map_err(|error| error.to_string())?;
                let events = if let Some(mut project) = fleet.projects.into_iter().find(|row| row.id == id) {
                    project.icon = icon;
                    project.accent_color = accent_color;
                    execute(Command::SaveProject { project })?
                } else {
                    vec![project_error("save_project_identity", "This project is no longer available.".into())]
                };
                (Some(Action::SaveProjectIdentity), events)
            }
            Ok(Request::Companion(action, reply)) => {
                let (events, result) = perform(action, &current_settings, &agents, &mut execute)?;
                replies.push((reply, result));
                (None, events)
            }
            Ok(request) => {
                let (action, events) = handle(request, &agents, &mut execute)?;
                (Some(action), events)
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                (None, events_rx.try_iter().map(|item| item.event).collect())
            }
        };
        if action.is_none() && events.is_empty() && replies.is_empty() {
            continue;
        }
        if !matches!(action, Some(Action::Rename)) {
            apply_live(&mut live, &events);
        }
        let sessions = core
            .sessions_snapshot()
            .map_err(|error| error.to_string())?;
        if let Some(host) = companion.upgrade() {
            let projects = events
                .iter()
                .any(|event| matches!(event, Event::ProjectSaved { .. } | Event::ProjectDeleted { .. }))
                .then(|| core.fleet_snapshot().map(|fleet| fleet.projects))
                .transpose()
                .map_err(|error| error.to_string())?;
            host.update(|world| {
                world.sessions = sessions.clone();
                world.live = live.clone();
                world.agents = companion_agents(&agents, &current_settings);
                world.subscription = Some(current_settings.open_code_subscription);
                if let Some(projects) = projects {
                    world.projects = projects;
                }
            });
        }
        // After the update, so the phone's next look already shows the change.
        for (reply, result) in replies {
            let _ = reply.send(result);
        }
        if updates
            .send(Update::Batch {
                action,
                events,
                sessions,
                live: live.clone(),
            })
            .is_err()
        {
            return Ok(());
        }
    }
}

fn project_error(operation: &str, message: String) -> Event {
    Event::OperationFailed { operation: operation.into(), session_id: None, message }
}

fn workspace_projects(path: &str) -> Result<Vec<PathBuf>, String> {
    let mut paths = Vec::new();
    let children = std::fs::read_dir(expand_project_path(path)?)
        .map_err(|error| format!("Could not open workspace folder: {error}"))?;
    for child in children {
        let child = child.map_err(|error| format!("Could not scan workspace folder: {error}"))?;
        let path = child.path();
        if child.file_name().to_string_lossy().starts_with('.') || !path.is_dir() {
            continue;
        }
        let git = path.join(".git");
        if git.is_dir() || git.is_file() {
            paths.push(path);
        }
    }
    paths.sort_unstable();
    Ok(paths)
}

fn expand_project_path(path: &str) -> Result<PathBuf, String> {
    Ok(if let Some(relative) = path.strip_prefix("~/") {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or("Could not resolve your home directory.")?
            .join(relative)
    } else {
        PathBuf::from(path)
    })
}

fn import_project(path: &str, projects: &[CoreProjectRecord]) -> Result<CoreProjectRecord, String> {
    let root = expand_project_path(path)?
        .canonicalize()
        .map_err(|error| format!("Could not open project folder: {error}"))?;
    if !root.is_dir() {
        return Err("Choose an existing folder.".into());
    }
    if projects.iter().any(|project| {
        let path = PathBuf::from(&project.root_path);
        path == root || path.canonicalize().is_ok_and(|path| path == root)
    }) {
        return Err("That folder is already in Projects.".into());
    }
    let name = root
        .file_name()
        .unwrap_or(root.as_os_str())
        .to_string_lossy()
        .into_owned();
    let root_path = root
        .into_os_string()
        .into_string()
        .map_err(|_| "The folder path is not valid UTF-8.")?;
    Ok(CoreProjectRecord {
        is_collaborative: false,
        id: uuid::Uuid::new_v4().to_string(),
        name,
        root_path,
        icon: None,
        accent_color: None,
    })
}

fn apply_live(live: &mut HashSet<String>, events: &[Event]) {
    for event in events {
        match event {
            Event::SessionStarted {
                session_id,
                tmux_session: Some(_),
            }
            | Event::SessionRestored { session_id, .. } => {
                live.insert(session_id.clone());
            }
            Event::SessionCreated { session } if session.pending_handoff.is_none() => {
                live.remove(&session.id);
            }
            Event::SessionDeleted { session_id } | Event::ProcessExited { session_id, .. } => {
                live.remove(session_id);
            }
            _ => {}
        }
    }
}

fn handle(
    request: Request,
    agents: &[AgentKind],
    execute: &mut impl FnMut(Command) -> Result<Vec<Event>, String>,
) -> Result<(Action, Vec<Event>), String> {
    let (action, command) = match request {
        Request::Create(input) => return create(input, None, agents, execute),
        Request::CreateLinked(input, issue) => return create(input, Some(issue), agents, execute),
        Request::Reattach { id } => (
            Action::Reattach,
            Command::ReattachLiveSession { session_id: id },
        ),
        Request::Restart { id, fresh } => (
            Action::Restart,
            Command::RestartSession {
                session_id: id,
                fresh,
            },
        ),
        Request::Delete {
            id,
            remove_worktree,
            delete_branch,
        } => (
            Action::Delete,
            Command::DeleteSession {
                session_id: id,
                remove_worktree: Some(remove_worktree),
                delete_branch: Some(delete_branch),
            },
        ),
        Request::Capture { id } => (
            Action::Capture,
            Command::CaptureScrollback { session_id: id },
        ),
        Request::Transition { id, to } => (
            Action::Transition,
            Command::Transition { session_id: id, to },
        ),
        Request::DeliverCiFix { id, text } => (
            Action::DeliverCiFix(id.clone()),
            Command::DeliverMessage {
                session_id: id,
                text,
            },
        ),
        Request::DeliverReview { id, text } => (
            Action::DeliverReview,
            Command::DeliverMessage {
                session_id: id,
                text,
            },
        ),
        Request::Handoff { id, agent } => (
            Action::Handoff,
            Command::HandoffSession {
                session_id: id,
                agent,
            },
        ),
        Request::SaveSettings(_) | Request::Rename(_) | Request::ImportProject { .. }
        | Request::ImportWorkspace { .. } | Request::SaveProjectIdentity { .. }
        | Request::SaveShare { .. } | Request::SetCollaborative { .. } | Request::StartShared(_)
        | Request::Companion(..) => {
            unreachable!("handled by the service worker")
        }
    };
    Ok((action, execute(command)?))
}
fn create(
    input: CreateSessionInput,
    linked_issue: Option<CoreIssueLinkRecord>,
    agents: &[AgentKind],
    execute: &mut impl FnMut(Command) -> Result<Vec<Event>, String>,
) -> Result<(Action, Vec<Event>), String> {
    if !std::path::Path::new(&input.working_directory).is_dir() {
        return Ok((
            Action::Create,
            vec![Event::OperationFailed {
                operation: "create_session".into(),
                session_id: None,
                message: "Enter an existing directory.".into(),
            }],
        ));
    }
    let deliver_goal = !input.goal.trim().is_empty();
    let agent = input.agent;
    let mut events = execute(Command::CreateSession {
        id: input.id,
        title: linked_issue.as_ref().map_or_else(
            || input.title,
            |issue| format!("#{} {}", issue.number, issue.title),
        ),
        goal: input.goal,
        agent,
        model: input.model,
        effort: input.effort,
        project_id: input.project_id,
        working_directory: input.working_directory,
        use_new_worktree: input.use_new_worktree,
        branch_name: input.branch_name,
        starting_mode: input.starting_mode,
        auto_start: false,
        linked_issue,
    })?;
    let created = events.iter().find_map(|event| match event {
        Event::SessionCreated { session } => Some(session.id.clone()),
        _ => None,
    });
    if let Some(id) = created {
        if agents.contains(&agent) {
            events.extend(execute(Command::StartSession {
                session_id: id.clone(),
                cols: 120,
                rows: 40,
                reattaching: false,
                deliver_goal,
            })?);
        } else {
            events.push(Event::OperationFailed {
                operation: "start_session".into(),
                session_id: Some(id.clone()),
                message: format!(
                    "{} executable not found",
                    if agent == AgentKind::CodexCli {
                        "Codex"
                    } else {
                        agent.display_name()
                    }
                ),
            });
        }
        if !events.iter().any(|event| matches!(event, Event::SessionStarted { session_id, tmux_session: Some(_) } if session_id == &id)) {
            events.extend(execute(Command::Transition { session_id: id, to: SessionStatus::Crashed })?);
        }
    }
    Ok((Action::Create, events))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flotilla_core::{
        hooks::config::hook_event_file_path,
        runtime::{
            locate_executable, run_command,
            tmux::{tmux_list_sessions, tmux_session_name},
            CommandSpec,
        },
    };
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::{collections::HashMap, os::unix::fs::PermissionsExt, time::Instant};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct Sandbox {
        root: PathBuf,
        socket: String,
        tmux_tmp: PathBuf,
    }

    impl Sandbox {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let pid = std::process::id();
            let root = PathBuf::from("/tmp").join(format!("ra-{tag}-{pid}-{n}"));
            let tmux_tmp = root.join("t");
            std::fs::create_dir_all(&tmux_tmp).unwrap();
            std::fs::create_dir_all(root.join("repo")).unwrap();
            std::fs::create_dir_all(root.join("bin")).unwrap();
            std::fs::create_dir_all(root.join("sup")).unwrap();
            Self {
                root,
                socket: format!("rt-{pid}-{n}"),
                tmux_tmp,
            }
        }

        fn config(&self, codex_path: Option<&str>) -> SessionRuntimeConfig {
            let mut cfg = SessionRuntimeConfig::memory_default(&self.root.join("sup"));
            cfg.db_path = self.root.join("s.sqlite").to_string_lossy().into_owned();
            cfg.tmux = Some(TmuxConfig {
                socket_name: self.socket.clone(),
                support_dir: self.root.join("sup").to_string_lossy().into_owned(),
                lifetime: TmuxServerLifetime::Daemon,
                fallback_if_unavailable: false,
                tmux_tmp_dir: Some(self.tmux_tmp.to_string_lossy().into_owned()),
            });
            cfg.tmux_executable = locate_executable("tmux".into(), None, None, vec![]);
            let mut env = std::env::vars().collect::<HashMap<String, String>>();
            env.insert("HOME".into(), self.root.to_string_lossy().into_owned());
            env.insert(
                "PATH".into(),
                format!(
                    "{}:{}",
                    self.root.join("bin").display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            );
            cfg.base_environment = env;
            if let Some(p) = codex_path {
                cfg.settings
                    .agent_overrides
                    .paths
                    .insert("codexCLI".into(), p.into());
            }
            cfg
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            if let Some(exe) = locate_executable("tmux".into(), None, None, vec![]) {
                let mut env = HashMap::new();
                env.insert(
                    "TMUX_TMPDIR".into(),
                    self.tmux_tmp.to_string_lossy().into_owned(),
                );
                let _ = run_command(
                    CommandSpec {
                        executable: exe,
                        arguments: ["-L", &self.socket, "kill-server"].map(String::from).into(),
                        working_directory: None,
                        environment_overrides: env,
                        removed_environment_keys: vec![],
                        stdin: None,
                        timeout_ms: Some(2_000),
                    },
                    None,
                );
            }
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn recv_until<F>(rx: &Receiver<Update>, timeout: Duration, mut pred: F) -> Update
    where
        F: FnMut(&Update) -> bool,
    {
        let deadline = Instant::now() + timeout;
        loop {
            let rem = deadline.saturating_duration_since(Instant::now());
            assert!(!rem.is_zero(), "timed out waiting for expected Update");
            let u = rx
                .recv_timeout(rem)
                .expect("channel closed while waiting for Update");
            if pred(&u) {
                return u;
            }
        }
    }

    #[test]
    fn a_phone_creates_and_deletes_sessions_without_touching_the_window() {
        let sb = Sandbox::new("phone");
        let codex = sb.root.join("bin/codex");
        std::fs::write(&codex, "#!/bin/sh\nexec sleep 60\n").unwrap();
        std::fs::set_permissions(&codex, std::fs::Permissions::from_mode(0o755)).unwrap();
        let service = SessionService::start_with_config(sb.config(codex.to_str()));
        assert!(!service.companion.as_ref().unwrap().is_enabled());
        let ask = |action| {
            let (reply, done) = mpsc::channel();
            service.send(Request::Companion(action, reply)).unwrap();
            done.recv_timeout(Duration::from_secs(20)).unwrap()
        };
        let draft = flotilla_core::present::draft::SessionDraft { agent: AgentKind::CodexCli, ..flotilla_core::present::draft::SessionDraft::modal() };
        let input = draft.launch(sb.root.join("repo").to_str().unwrap(), "").unwrap();
        let id = ask(companion::Action::Create(input)).unwrap().expect("a new session's id");
        recv_until(&service.updates, Duration::from_secs(5), |update| {
            matches!(update, Update::Batch { action: None, sessions, live, .. } if sessions.len() == 1 && live.contains(&id))
        });
        assert!(ask(companion::Action::Deliver { id: "missing".into(), text: "hi".into() }).is_err());
        let Update::Batch { events, .. } = recv_until(&service.updates, Duration::from_secs(5), |update| {
            matches!(update, Update::Batch { .. })
        }) else { unreachable!() };
        assert!(!events.iter().any(|event| matches!(event, Event::OperationFailed { .. })));
        assert_eq!(ask(companion::Action::Delete { id, remove_worktree: false }), Ok(None));
    }

    #[test]
    fn workspace_import_persists_checkouts_and_worktrees_once() {
        let sb = Sandbox::new("workspace");
        let project = sb.root.join("repo");
        let worktree = sb.root.join("worktree");
        std::fs::create_dir(project.join(".git")).unwrap();
        std::fs::create_dir_all(sb.root.join(".hidden/.git")).unwrap();
        std::fs::create_dir_all(sb.root.join("other/nested/.git")).unwrap();
        std::fs::create_dir(&worktree).unwrap();
        std::fs::write(worktree.join(".git"), "gitdir: ../repo/.git/worktrees/worktree").unwrap();

        let mut config = sb.config(None);
        config.tmux = None;
        let service = SessionService::start_with_config(config.clone());
        let batches = |service: &SessionService| {
            service.send(Request::ImportWorkspace { path: sb.root.to_str().unwrap().into() }).unwrap();
            let Update::Batch { events, .. } = recv_until(&service.updates, Duration::from_secs(5), |update| {
                matches!(update, Update::Batch { action: Some(Action::ImportWorkspace), .. })
            }) else { unreachable!() };
            events
        };
        let saved: Vec<_> = batches(&service).into_iter().filter_map(|event| match event {
            Event::ProjectSaved { project } => Some(project),
            _ => None,
        }).collect();
        assert_eq!(saved.iter().map(|project| project.name.as_str()).collect::<Vec<_>>(), ["repo", "worktree"]);

        let edited = &saved[0];
        let icon = Some(flotilla_core::store::CoreProjectIcon::Emoji { value: "🚀".into() });
        service.send(Request::SaveProjectIdentity {
            id: edited.id.clone(), icon: icon.clone(), accent_color: Some("#F59E0B".into()),
        }).unwrap();
        recv_until(&service.updates, Duration::from_secs(5), |update| {
            matches!(update, Update::Batch { action: Some(Action::SaveProjectIdentity), .. })
        });
        drop(service);

        let reopened = SessionService::start_with_config(config);
        let Update::Catalog { projects, .. } = recv_until(&reopened.updates, Duration::from_secs(5), |update| {
            matches!(update, Update::Catalog { .. })
        }) else { unreachable!() };
        assert_eq!(projects.len(), 2);
        let persisted = projects.iter().find(|row| row.id == edited.id).unwrap();
        assert!(matches!(&persisted.icon, Some(flotilla_core::store::CoreProjectIcon::Emoji { value }) if value == "🚀"));
        assert_eq!(persisted.accent_color.as_deref(), Some("#F59E0B"));
        assert_eq!(persisted.root_path, edited.root_path);
        assert!(matches!(batches(&reopened).as_slice(), [Event::OperationFailed { .. }]));
    }

    #[test]
    fn create_running_hook_status_reattach_restart_and_delete_lifecycle() {
        let sb = Sandbox::new("lifecycle");
        let agent = sb.root.join("bin/codex");
        let launch_count = sb.root.join("launches");
        std::fs::write(
            &agent,
            format!(
                "#!/bin/sh\nprintf 'x\\n' >> '{}'\nprintf 'ready\\n'\nif [ -n \"${{FLOTILLA_HOOK_EVENT_FILE:-}}\" ]; then\n  printf '{{\"hook_event_name\":\"Stop\",\"session_id\":\"codex-1\"}}\\n' >> \"$FLOTILLA_HOOK_EVENT_FILE\"\nfi\nsleep 30\n",
                launch_count.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();

        let cfg = sb.config(Some(agent.to_str().unwrap()));
        let tmux_cfg = cfg.tmux.clone().unwrap();
        let tmux_exe = cfg.tmux_executable.clone().unwrap();

        let svc1 = SessionService::start_with_config(cfg.clone());
        let Update::Ready { sessions, .. } =
            recv_until(&svc1.updates, Duration::from_secs(5), |u| {
                matches!(u, Update::Ready { .. })
            })
        else {
            unreachable!()
        };
        assert!(sessions.is_empty());

        svc1.send(Request::Create(
            {
                let mut draft = flotilla_core::present::draft::SessionDraft::default();
                draft.select_agent(AgentKind::CodexCli);
                draft
            }
            .launch(sb.root.join("repo").to_str().unwrap(), "Ship Rune")
            .unwrap(),
        ))
        .unwrap();
        let Update::Batch {
            events,
            sessions,
            live,
            ..
        } = recv_until(&svc1.updates, Duration::from_secs(5), |u| {
            matches!(
                u,
                Update::Batch {
                    action: Some(Action::Create),
                    ..
                }
            )
        })
        else {
            unreachable!()
        };
        let id = sessions[0].id.clone();
        assert!(
            events.iter().any(|e| matches!(
                e,
                Event::SessionStarted {
                    tmux_session: Some(_),
                    ..
                }
            )),
            "events: {events:?}"
        );
        assert!(live.contains(&id), "events: {events:?}, live: {live:?}");
        assert_eq!(sessions[0].status, Some(SessionStatus::Working));

        // Hook-driven transition to ReadyForReview while running.
        recv_until(
            &svc1.updates,
            Duration::from_secs(5),
            |u| matches!(u, Update::Batch { action: None, sessions, .. } if sessions.iter().any(|s| s.id == id && s.status == Some(SessionStatus::ReadyForReview))),
        );
        assert_eq!(
            std::fs::read_to_string(&launch_count)
                .unwrap()
                .lines()
                .count(),
            1
        );

        // Drop first service and reopen -> must reattach without launching a duplicate process.
        drop(svc1);
        let svc2 = SessionService::start_with_config(cfg.clone());
        let Update::Ready { sessions, live } =
            recv_until(&svc2.updates, Duration::from_secs(5), |u| {
                matches!(u, Update::Ready { .. })
            })
        else {
            unreachable!()
        };
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].id, id);
        assert!(live.contains(&id));
        assert_eq!(
            std::fs::read_to_string(&launch_count)
                .unwrap()
                .lines()
                .count(),
            1
        );

        // Post-reattach hook line transitions back to Working.
        let ev_file = hook_event_file_path(
            id.clone(),
            sb.root.join("sup").to_string_lossy().into_owned(),
        );
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&ev_file)
            .unwrap();
        std::io::Write::write_all(&mut f, b"{\"hook_event_name\":\"UserPromptSubmit\"}\n").unwrap();
        drop(f);
        recv_until(
            &svc2.updates,
            Duration::from_secs(5),
            |u| matches!(u, Update::Batch { action: None, sessions, .. } if sessions.iter().any(|s| s.id == id && s.status == Some(SessionStatus::Working))),
        );

        // Explicit restart launches a new pane and preserves ID.
        svc2.send(Request::Restart {
            id: id.clone(),
            fresh: false,
        })
        .unwrap();
        let Update::Batch { sessions, live, .. } =
            recv_until(&svc2.updates, Duration::from_secs(5), |u| {
                matches!(
                    u,
                    Update::Batch {
                        action: Some(Action::Restart),
                        ..
                    }
                )
            })
        else {
            unreachable!()
        };
        assert!(live.contains(&id));
        assert_eq!(sessions[0].id, id);
        let deadline = Instant::now() + Duration::from_secs(3);
        while std::fs::read_to_string(&launch_count)
            .unwrap_or_default()
            .lines()
            .count()
            < 2
        {
            assert!(Instant::now() < deadline, "restarted agent did not execute");
            thread::sleep(Duration::from_millis(25));
        }

        // Explicit delete removes record and tmux pane.
        svc2.send(Request::Delete {
            id: id.clone(),
            remove_worktree: false,
            delete_branch: false,
        })
        .unwrap();
        let Update::Batch {
            events,
            sessions,
            live,
            ..
        } = recv_until(&svc2.updates, Duration::from_secs(5), |u| {
            matches!(
                u,
                Update::Batch {
                    action: Some(Action::Delete),
                    ..
                }
            )
        })
        else {
            unreachable!()
        };
        assert!(events
            .iter()
            .any(|e| matches!(e, Event::SessionDeleted { session_id } if session_id == &id)));
        assert!(sessions.is_empty());
        assert!(!live.contains(&id));
        assert!(!tmux_list_sessions(tmux_exe, tmux_cfg).contains(&tmux_session_name(id)));
    }

    #[test]
    fn missing_binary_and_unavailable_tmux_report_errors_without_losing_unrelated_sessions() {
        let sb = Sandbox::new("failures");
        let missing_cfg = sb.config(Some("/nonexistent/codex-bin"));
        let svc = SessionService::start_with_config(missing_cfg);
        recv_until(&svc.updates, Duration::from_secs(5), |u| {
            matches!(u, Update::Ready { .. })
        });

        svc.send(Request::Create(
            {
                let mut draft = flotilla_core::present::draft::SessionDraft::default();
                draft.select_agent(AgentKind::CodexCli);
                draft
            }
            .launch(sb.root.join("repo").to_str().unwrap(), "Missing bin")
            .unwrap(),
        ))
        .unwrap();
        let Update::Batch {
            events,
            sessions,
            live,
            ..
        } = recv_until(&svc.updates, Duration::from_secs(5), |u| {
            matches!(
                u,
                Update::Batch {
                    action: Some(Action::Create),
                    ..
                }
            )
        })
        else {
            unreachable!()
        };
        assert!(events.iter().any(|e| matches!(e, Event::OperationFailed { operation, .. } if operation == "start_session")));
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].status, Some(SessionStatus::Crashed));
        assert!(!live.contains(&sessions[0].id));
        let first_id = sessions[0].id.clone();
        drop(svc);

        // Unavailable tmux on second service preserves first session and reports start failure on new create.
        let mut no_tmux_cfg = sb.config(Some("/bin/sh"));
        no_tmux_cfg.tmux_executable = Some("/nonexistent/tmux-bin".into());
        let svc2 = SessionService::start_with_config(no_tmux_cfg);
        let Update::Ready { sessions, .. } =
            recv_until(&svc2.updates, Duration::from_secs(5), |u| {
                matches!(u, Update::Ready { .. })
            })
        else {
            unreachable!()
        };
        assert!(sessions.iter().any(|s| s.id == first_id));

        svc2.send(Request::Create(
            {
                let mut draft = flotilla_core::present::draft::SessionDraft::default();
                draft.select_agent(AgentKind::CodexCli);
                draft
            }
            .launch(sb.root.join("repo").to_str().unwrap(), "No tmux")
            .unwrap(),
        ))
        .unwrap();
        let Update::Batch {
            events, sessions, ..
        } = recv_until(&svc2.updates, Duration::from_secs(5), |u| {
            matches!(
                u,
                Update::Batch {
                    action: Some(Action::Create),
                    ..
                }
            )
        })
        else {
            unreachable!()
        };
        assert!(events.iter().any(|e| matches!(e, Event::OperationFailed { operation, .. } if operation == "start_session")));
        assert_eq!(sessions.len(), 2);
        assert!(sessions.iter().any(|s| s.id == first_id));
    }

    #[test]
    fn storage_error_produces_fatal_and_failed_delete_preserves_session() {
        let sb = Sandbox::new("store");
        let mut bad_cfg = sb.config(None);
        // Point db_path at an existing directory so SQLite open fails.
        bad_cfg.db_path = sb.root.join("repo").to_string_lossy().into_owned();
        let svc = SessionService::start_with_config(bad_cfg);
        let Update::Fatal(msg) = recv_until(&svc.updates, Duration::from_secs(5), |u| {
            matches!(u, Update::Fatal(_))
        }) else {
            unreachable!()
        };
        assert!(msg.contains("Cannot open session storage"));

        // Create a live session, make the DB directory & file read-only, and verify failed delete preserves both record and pane.
        let agent = sb.root.join("bin/codex");
        std::fs::write(&agent, "#!/bin/sh\nsleep 30\n").unwrap();
        std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
        let db_dir = sb.root.join("db");
        std::fs::create_dir_all(&db_dir).unwrap();
        let mut cfg = sb.config(Some(agent.to_str().unwrap()));
        let db_path = db_dir.join("s.sqlite");
        cfg.db_path = db_path.to_string_lossy().into_owned();
        let svc2 = SessionService::start_with_config(cfg.clone());
        recv_until(&svc2.updates, Duration::from_secs(5), |u| {
            matches!(u, Update::Ready { .. })
        });

        svc2.send(Request::Create(
            {
                let mut draft = flotilla_core::present::draft::SessionDraft::default();
                draft.select_agent(AgentKind::CodexCli);
                draft
            }
            .launch(
                sb.root.join("repo").to_str().unwrap(),
                "Keep on failed delete",
            )
            .unwrap(),
        ))
        .unwrap();
        let Update::Batch { sessions, live, .. } =
            recv_until(&svc2.updates, Duration::from_secs(5), |u| {
                matches!(
                    u,
                    Update::Batch {
                        action: Some(Action::Create),
                        ..
                    }
                )
            })
        else {
            unreachable!()
        };
        let id = sessions[0].id.clone();
        assert!(live.contains(&id));
        drop(svc2);

        std::fs::set_permissions(&db_path, std::fs::Permissions::from_mode(0o444)).unwrap();
        std::fs::set_permissions(&db_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let svc3 = SessionService::start_with_config(cfg);
        recv_until(&svc3.updates, Duration::from_secs(5), |u| {
            matches!(u, Update::Ready { .. })
        });
        svc3.send(Request::Delete {
            id: id.clone(),
            remove_worktree: false,
            delete_branch: false,
        })
        .unwrap();
        let Update::Batch {
            events,
            sessions,
            live,
            ..
        } = recv_until(&svc3.updates, Duration::from_secs(5), |u| {
            matches!(
                u,
                Update::Batch {
                    action: Some(Action::Delete),
                    ..
                }
            )
        })
        else {
            unreachable!()
        };
        std::fs::set_permissions(&db_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&db_path, std::fs::Permissions::from_mode(0o644)).unwrap();

        assert!(events.iter().any(|e| matches!(e, Event::OperationFailed { operation, .. } if operation == "delete_session")));
        assert_eq!(sessions.len(), 1);
        assert!(live.contains(&id));
    }

    #[test]
    fn settings_save_persists_across_service_reopen() {
        let sb = Sandbox::new("settings-persist");
        let worktrees = sb.root.join("custom-worktrees");
        std::fs::create_dir_all(&worktrees).unwrap();

        let svc = SessionService::start_with_config(sb.config(None));
        let Update::Settings { error, .. } =
            recv_until(&svc.updates, Duration::from_secs(5), |u| {
                matches!(u, Update::Settings { .. })
            })
        else {
            unreachable!()
        };
        assert_eq!(error, None);
        let _ = recv_until(&svc.updates, Duration::from_secs(5), |u| {
            matches!(u, Update::Ready { .. })
        });

        let mut updated = CoreAppSettings::default_with_worktree_dir(&worktrees.to_string_lossy());
        updated.appearance = flotilla_core::settings::CoreAppearanceMode::Light;
        updated.git.worktree_on_session_delete =
            flotilla_core::settings::CoreWorktreeOnSessionDelete::Remove;
        updated.git.delete_branch_with_worktree = true;
        updated.terminal.font_size = 17.0;
        updated.session_defaults.create_worktree_by_default = false;
        updated.workspace.sidebar_rail_labels = true;

        svc.send(Request::SaveSettings(updated.clone())).unwrap();
        let Update::Settings { values, error } =
            recv_until(&svc.updates, Duration::from_secs(5), |u| {
                matches!(u, Update::Settings { .. })
            })
        else {
            unreachable!()
        };
        assert_eq!(error, None);
        assert_eq!(values, updated);
        drop(svc);

        let reopened = SessionService::start_with_config(sb.config(None));
        let Update::Settings { values, error } =
            recv_until(&reopened.updates, Duration::from_secs(5), |u| {
                matches!(u, Update::Settings { .. })
            })
        else {
            unreachable!()
        };
        assert_eq!(error, None);
        assert_eq!(values, updated);
    }
}
