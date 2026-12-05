#![forbid(unsafe_code)]
mod api;
mod ui;
include!(concat!(env!("OUT_DIR"), "/fixtures.rs"));
use api::{Action, Request, SessionService, Update};
use flotilla_core::{
    core::Event,
    domain::AgentKind,
    git::{Git, GitDiffStat},
    present::{
        draft::SessionDraft,
        sidebar::{FleetGroup, FleetSmartList, SessionScope, SidebarState},
    },
    project::knowledge::Kind as KnowledgeKind,
    store::{CoreIssueLinkRecord, CoreProjectRecord, CoreSessionRecord},
};
use flotilla_rune_mvp::terminal::Terminal;
use rune::{AppSpec, Ime, Key, KeyEvent, TextEdit, Tx};
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

#[derive(Clone)]
enum Confirmation {
    Delete(String),
    RestartFresh(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
enum Destination {
    #[default]
    Home,
    AllSessions,
    SmartList(FleetSmartList),
    Project(String),
    Session(String),
    ProjectTool(String, ui::shell::ProjectTool),
}

impl Destination {
    pub(crate) fn is_collection(&self) -> bool {
        matches!(self, Self::AllSessions | Self::SmartList(_))
    }
}

struct AppState {
    service: SessionService,
    settings: ui::settings::SettingsState,
    handoff: Option<String>,
    fixture: bool,
    live: HashSet<String>,
    terminal: Option<(String, Terminal)>,
    terminal_error: Option<String>,
    sessions: Vec<CoreSessionRecord>,
    selected: Option<String>,
    focused_session_id: Option<String>,
    destination: Destination,
    presentation: ui::shell::Presentation,
    session_group: FleetGroup,
    grid_membership: Vec<String>,
    ci_needs_you: HashSet<String>,
    back: Vec<Destination>,
    forward: Vec<Destination>,
    marks: HashSet<Destination>,
    navigator_visible: bool,
    projects: Vec<CoreProjectRecord>,
    agents: Vec<AgentKind>,
    draft: SessionDraft,
    sidebar: SidebarState,
    assets: Option<ui::Assets>,
    inspector_open: bool,
    show_output: bool,
    picker: Option<&'static str>,
    diff_stats: HashMap<String, GitDiffStat>,
    next_diff: Instant,
    stats_rx: Option<Receiver<HashMap<String, GitDiffStat>>>,
    directory: TextEdit,
    goal: TextEdit,
    search: TextEdit,
    rename_session: Option<String>,
    rename_title: TextEdit,
    creating: bool,
    stay_on_create: bool,
    refocus_goal: bool,
    ready: bool,
    busy: bool,
    confirmation: Option<Confirmation>,
    palette: ui::palette::PaletteState,
    overlay_origin: Option<Option<String>>,
    message: Option<String>,
    changes: ui::inspector::Changes,
    project_files: HashMap<String, ui::project_files::Files>,
    project_issues: HashMap<String, ui::project_issues::Issues>,
    project_knowledge: HashMap<(String, KnowledgeKind), ui::project_knowledge::Knowledge>,
    issue_draft: Option<(CoreIssueLinkRecord, TextEdit)>,
    monaco: ui::monaco::Monaco,
}
impl Default for AppState {
    fn default() -> Self {
        Self::with_service(SessionService::start())
    }
}
impl AppState {
    fn with_service(service: SessionService) -> Self {
        Self {
            settings: ui::settings::SettingsState::new(
                flotilla_core::settings::CoreAppSettings::default_with_worktree_dir(
                    &std::path::Path::new(&service.tmux.support_dir)
                        .join("worktrees")
                        .to_string_lossy(),
                ),
            ),
            handoff: None,
            service,
            fixture: false,
            live: HashSet::new(),
            terminal: None,
            terminal_error: None,
            sessions: Vec::new(),
            selected: None,
            focused_session_id: None,
            destination: Destination::Home,
            presentation: ui::shell::Presentation::default(),
            session_group: FleetGroup::default(),
            grid_membership: Vec::new(),
            ci_needs_you: HashSet::new(),
            back: Vec::new(),
            forward: Vec::new(),
            marks: HashSet::new(),
            navigator_visible: true,
            projects: Vec::new(),
            agents: Vec::new(),
            draft: SessionDraft::modal(),
            sidebar: SidebarState::default(),
            assets: None,
            inspector_open: false,
            show_output: false,
            picker: None,
            diff_stats: HashMap::new(),
            next_diff: Instant::now(),
            stats_rx: None,
            directory: TextEdit::new(""),
            goal: TextEdit::new(""),
            search: TextEdit::new(""),
            rename_session: None,
            rename_title: TextEdit::new(""),
            creating: false,
            stay_on_create: false,
            refocus_goal: false,
            ready: false,
            busy: false,
            confirmation: None,
            palette: ui::palette::PaletteState::default(),
            overlay_origin: None,
            message: Some("Opening session storage…".into()),
            changes: ui::inspector::Changes::default(),
            project_files: HashMap::new(),
            project_issues: HashMap::new(),
            project_knowledge: HashMap::new(),
            issue_draft: None,
            monaco: ui::monaco::Monaco::default(),
        }
    }
    fn request(&mut self, request: Request) {
        if self.fixture || !self.ready || self.busy {
            return;
        }
        if matches!(request, Request::Restart { .. }) {
            self.terminal = None;
            self.terminal_error = None;
        }
        if matches!(request, Request::Reattach { .. }) {
            if self
                .terminal
                .as_ref()
                .is_some_and(|(_, terminal)| terminal.disconnected())
            {
                self.terminal = None;
            }
            self.terminal_error = None;
        }
        match self.service.send(request) {
            Ok(()) => {
                self.busy = true;
                self.message = Some("Working…".into());
            }
            Err(error) => self.message = Some(error),
        }
    }
    fn general_directory_string(&self) -> String {
        let dir = std::path::Path::new(&self.service.tmux.support_dir).join("general");
        if std::fs::create_dir_all(&dir).is_ok() {
            dir.to_string_lossy().into_owned()
        } else {
            std::env::temp_dir().to_string_lossy().into_owned()
        }
    }

    fn is_general_directory(&self, path: &str) -> bool {
        let trimmed = path.trim();
        trimmed.is_empty() || trimmed == self.general_directory_string()
    }

    fn create(&mut self) {
        match self.draft.launch(&self.directory.text, &self.goal.text) {
            Ok(input) => {
                let request = match &self.issue_draft {
                    Some((issue, _)) => Request::CreateLinked(input, issue.clone()),
                    None => Request::Create(input),
                };
                self.request(request);
            }
            Err(error) => {
                self.stay_on_create = false;
                self.message = Some(error);
            }
        }
    }

    fn create_with_stay(&mut self, stay: bool) {
        self.stay_on_create = stay;
        self.create();
    }

    fn open_settings(&mut self, tx: &mut Tx) {
        if self.settings.open
            || self.creating
            || self.confirmation.is_some()
            || self.handoff.is_some()
        {
            return;
        }
        self.remember_overlay_focus(tx);
        self.palette.open = false;
        self.settings.show();
        tx.focus("settings-search", true);
    }

    fn select_draft_project(&mut self, project: Option<&CoreProjectRecord>) {
        self.draft.select_project(project);
        self.draft.new_worktree &= self
            .settings
            .values
            .session_defaults
            .create_worktree_by_default;
    }

    fn open_palette(&mut self, tx: &mut Tx) {
        if self.creating || self.confirmation.is_some() {
            return;
        }
        if self.palette.open {
            self.dismiss_overlay(tx);
            return;
        }
        self.remember_overlay_focus(tx);
        self.palette.open = true;
        self.palette.query = TextEdit::new("");
        self.palette.selected_index = 0;
        tx.focus("palette-search", true);
    }

    fn open_create(&mut self, tx: &mut Tx) {
        if self.ready
            && !self.fixture
            && !self.busy
            && !self.creating
            && self.confirmation.is_none()
        {
            self.remember_overlay_focus(tx);
            self.palette.open = false;
            self.creating = true;
            self.stay_on_create = false;
            self.message = None;
            self.draft.requires_goal = false;
            let preferred = &self
                .settings
                .values
                .session_defaults
                .default_agent_raw_value;
            if let Some(agent) = self
                .agents
                .iter()
                .find(|agent| agent.case_name() == preferred)
            {
                self.draft.select_agent(*agent);
            }
            if let Some(project) = self.active_project().cloned() {
                self.select_draft_project(Some(&project));
                self.directory = TextEdit::new(&project.root_path);
            } else if self.directory.text.trim().is_empty() {
                self.select_draft_project(None);
                self.directory = TextEdit::new(&self.general_directory_string());
            }
            tx.focus("goal", true);
        }
    }

    fn open_issue_create(
        &mut self,
        project_id: &str,
        issue: CoreIssueLinkRecord,
        goal: &str,
        tx: &mut Tx,
    ) {
        if !matches!(&self.destination, Destination::ProjectTool(id, ui::shell::ProjectTool::Issues) if id == project_id)
        {
            return;
        }
        let Some(project) = self
            .projects
            .iter()
            .find(|project| project.id == project_id)
            .cloned()
        else {
            return;
        };
        let was_creating = self.creating;
        self.open_create(tx);
        if !was_creating && self.creating {
            self.select_draft_project(Some(&project));
            self.directory = TextEdit::new(&project.root_path);
            let previous_goal = std::mem::replace(&mut self.goal, TextEdit::new(goal));
            self.issue_draft = Some((issue, previous_goal));
        }
    }

    fn remember_overlay_focus(&mut self, tx: &Tx) {
        self.overlay_origin
            .get_or_insert_with(|| tx.focused().map(str::to_owned));
    }

    fn open_confirmation(&mut self, confirmation: Confirmation, tx: &mut Tx) {
        if !self.busy {
            self.remember_overlay_focus(tx);
            tx.focus(
                match &confirmation {
                    Confirmation::Delete(_) => "cancel-delete-session",
                    Confirmation::RestartFresh(_) => "cancel-restart-fresh-session",
                },
                true,
            );
            self.confirmation = Some(confirmation);
        }
    }

    fn dismiss_overlay(&mut self, tx: &mut Tx) {
        if !self.busy {
            self.creating = false;
            if let Some((_, previous_goal)) = self.issue_draft.take() {
                self.goal = previous_goal;
            }
            self.stay_on_create = false;
            self.picker = None;
            self.confirmation = None;
            self.palette.open = false;
            self.settings.open = false;
            self.handoff = None;
            match self.overlay_origin.take() {
                Some(Some(key)) => tx.focus(key, true),
                Some(None) => tx.blur(),
                None => {}
            }
        }
    }

    fn begin_rename(&mut self, id: &str, title: &str, tx: &mut Tx) {
        if self.fixture
            || self.busy
            || self
                .sessions
                .iter()
                .any(|session| session.id == id && session.pending_handoff.is_some())
        {
            return;
        }
        self.rename_session = Some(id.to_owned());
        self.rename_title = TextEdit::new(title);
        tx.focus("session-title-field", true);
    }

    fn commit_rename(&mut self, tx: &mut Tx) {
        let Some(id) = self.rename_session.take() else {
            return;
        };
        let title = self.rename_title.text.trim().to_owned();
        if !title.is_empty() {
            if let Some(mut session) = self.sessions.iter().find(|s| s.id == id).cloned() {
                if session.title != title {
                    session.title = title;
                    self.request(Request::Rename(session));
                }
            }
        }
        tx.focus(
            if self.terminal.is_some() {
                "session-terminal"
            } else {
                "session-title"
            },
            true,
        );
    }

    fn cancel_rename(&mut self, tx: &mut Tx) {
        if self.rename_session.take().is_some() {
            tx.focus(
                if self.terminal.is_some() {
                    "session-terminal"
                } else {
                    "session-title"
                },
                true,
            );
        }
    }

    fn project_for<'a>(&'a self, destination: &'a Destination) -> Option<&'a str> {
        match destination {
            Destination::Project(id) | Destination::ProjectTool(id, _) => Some(id),
            Destination::Session(id) => self
                .sessions
                .iter()
                .find(|row| row.id == *id)?
                .project_id
                .as_deref(),
            Destination::AllSessions | Destination::SmartList(_) => self.session_group.project_id(),
            Destination::Home => None,
        }
    }

    pub(crate) fn session_scope(&self) -> SessionScope {
        match &self.destination {
            Destination::SmartList(list) => SessionScope {
                group: self.session_group.clone(),
                smart_list: Some(*list),
            },
            Destination::Project(id) | Destination::ProjectTool(id, _) => SessionScope {
                group: FleetGroup::Project(id.clone()),
                smart_list: None,
            },
            Destination::Home | Destination::AllSessions | Destination::Session(_) => {
                SessionScope {
                    group: self.session_group.clone(),
                    smart_list: None,
                }
            }
        }
    }

    pub(crate) fn scoped_sessions(&self) -> Vec<&CoreSessionRecord> {
        self.session_scope()
            .apply(&self.sessions, &self.projects, &self.ci_needs_you)
    }

    pub(crate) fn set_session_group(&mut self, group: FleetGroup) {
        self.session_group = group;
    }

    pub(crate) fn set_presentation(&mut self, presentation: ui::shell::Presentation) {
        self.presentation = presentation;
        if presentation == ui::shell::Presentation::Focus
            && self.destination.is_collection()
            && self.selected.is_some()
            && !self.fixture
        {
            self.attach_terminal();
        }
    }

    #[allow(dead_code)]
    pub(crate) fn toggle_presentation(&mut self, presentation: ui::shell::Presentation) {
        if self.destination.is_collection() && self.presentation == presentation {
            self.set_presentation(ui::shell::Presentation::Focus);
        } else {
            self.navigate(Destination::AllSessions);
            self.set_presentation(presentation);
        }
    }

    #[allow(dead_code)]
    pub(crate) fn toggle_grid_membership(&mut self, session_id: &str) {
        if let Some(pos) = self.grid_membership.iter().position(|id| id == session_id) {
            self.grid_membership.remove(pos);
        } else if self.sessions.iter().any(|row| row.id == session_id) {
            self.grid_membership.push(session_id.to_owned());
        }
    }

    fn prune_scope(&mut self) {
        let valid_projects: HashSet<String> = self
            .projects
            .iter()
            .map(|project| project.id.clone())
            .collect();
        self.session_group.prune(&valid_projects);
        let valid_sessions: HashSet<&str> = self
            .sessions
            .iter()
            .map(|session| session.id.as_str())
            .collect();
        self.grid_membership
            .retain(|id| valid_sessions.contains(id.as_str()));
        if self
            .focused_session_id
            .as_deref()
            .is_some_and(|id| !valid_sessions.contains(id))
        {
            self.focused_session_id = None;
        }
        if self.destination.is_collection() {
            self.selected = self.focused_session_id.clone();
        }
    }

    fn active_project(&self) -> Option<&CoreProjectRecord> {
        let id = if self.marks.is_empty() {
            self.project_for(&self.destination)?
        } else {
            let mut marks = self.marks.iter();
            let id = self.project_for(marks.next()?)?;
            if !marks.all(|mark| self.project_for(mark) == Some(id)) {
                return None;
            }
            id
        };
        self.projects.iter().find(|project| project.id == id)
    }

    fn available(&self, destination: &Destination) -> bool {
        match destination {
            Destination::Home | Destination::AllSessions | Destination::SmartList(_) => true,
            Destination::Project(id) | Destination::ProjectTool(id, _) => {
                self.projects.iter().any(|project| project.id == *id)
            }
            Destination::Session(id) => self.sessions.iter().any(|session| session.id == *id),
        }
    }

    fn history_entry(&self, forward: bool) -> Option<usize> {
        let history = if forward { &self.forward } else { &self.back };
        history
            .iter()
            .rposition(|entry| self.available(entry) && entry != &self.destination)
    }

    fn travel(&mut self, forward: bool) -> bool {
        let Some(index) = self.history_entry(forward) else {
            return false;
        };
        let (source, target) = if forward {
            (&mut self.forward, &mut self.back)
        } else {
            (&mut self.back, &mut self.forward)
        };
        source.truncate(index + 1);
        let destination = source.pop().unwrap();
        target.push(self.destination.clone());
        self.marks.clear();
        self.show_destination(destination);
        true
    }

    fn click_destination(&mut self, destination: Destination, tx: &mut Tx) {
        if !tx.mods().primary() || self.destination == Destination::Home {
            self.navigate(destination);
            return;
        }
        if self.marks.is_empty() {
            let current = match &self.destination {
                Destination::ProjectTool(id, _) => Destination::Project(id.clone()),
                current => current.clone(),
            };
            if current != destination {
                self.marks.extend([current, destination]);
            }
        } else if !self.marks.remove(&destination) {
            self.marks.insert(destination);
        } else if self.marks.len() == 1 {
            let remaining = self.marks.iter().next().unwrap().clone();
            self.navigate(remaining);
        }
    }

    fn navigate(&mut self, destination: Destination) {
        if !self.available(&destination) {
            return;
        }
        self.marks.clear();
        if self.destination != destination {
            self.back.push(self.destination.clone());
            self.forward.clear();
            self.show_destination(destination);
        }
    }

    fn select(&mut self, id: String) {
        self.navigate(Destination::Session(id));
    }

    fn show_destination(&mut self, destination: Destination) {
        self.selected = match &destination {
            Destination::Session(id) => {
                self.focused_session_id = Some(id.clone());
                Some(id.clone())
            }
            Destination::AllSessions | Destination::SmartList(_) => self
                .focused_session_id
                .clone()
                .filter(|id| self.sessions.iter().any(|row| &row.id == id)),
            Destination::Home | Destination::Project(_) | Destination::ProjectTool(_, _) => None,
        };
        self.destination = destination;
        self.enter_project_tool();
        self.rename_session = None;
        self.show_output = false;
        self.terminal = None;
        self.terminal_error = None;
        let Some(id) = self.selected.clone().filter(|_| !self.fixture) else {
            return;
        };
        self.attach_terminal();
        if let Err(error) = self.service.send(Request::Capture { id: id.clone() }) {
            self.message = Some(error);
        }
        if self.inspector_open {
            self.refresh_diff();
        }
    }

    fn enter_project_tool(&mut self) {
        use ui::shell::ProjectTool;
        let Destination::ProjectTool(id, tool) = &self.destination else {
            return;
        };
        let Some(project) = self
            .projects
            .iter()
            .find(|project| &project.id == id)
            .cloned()
        else {
            return;
        };
        match tool {
            ProjectTool::Files => ui::project_files::enter(self, &project.root_path),
            ProjectTool::Issues => ui::project_issues::enter(self, &project),
            ProjectTool::Skills => {
                ui::project_knowledge::enter(self, &project.root_path, KnowledgeKind::Skills)
            }
            ProjectTool::Rules => {
                ui::project_knowledge::enter(self, &project.root_path, KnowledgeKind::Rules)
            }
            ProjectTool::Git => {}
        }
    }

    fn save_project_document(&mut self) -> bool {
        use ui::shell::ProjectTool;
        let Destination::ProjectTool(id, tool) = &self.destination else {
            return false;
        };
        let Some(root) = self
            .projects
            .iter()
            .find(|project| &project.id == id)
            .map(|project| project.root_path.clone())
        else {
            return false;
        };
        match tool {
            ProjectTool::Files => ui::project_files::save(self, &root),
            ProjectTool::Skills => ui::project_knowledge::save(self, &root, KnowledgeKind::Skills),
            ProjectTool::Rules => ui::project_knowledge::save(self, &root, KnowledgeKind::Rules),
            _ => return false,
        }
        true
    }

    fn refresh_diff(&mut self) {
        ui::inspector::refresh(self);
    }
    fn attach_terminal(&mut self) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        if !self.live.contains(&id)
            || self
                .terminal
                .as_ref()
                .is_some_and(|(current, _)| current == &id)
        {
            return;
        }
        match Terminal::attach_with_font(
            &id,
            &self.service.tmux,
            &self.service.tmux_executable,
            self.settings.values.terminal.font_size as f32,
        ) {
            Ok(terminal) => {
                self.terminal = Some((id, terminal));
                self.terminal_error = None;
            }
            Err(error) => self.terminal_error = Some(error),
        }
    }
    fn apply_update(&mut self, update: Update) {
        match update {
            Update::Ready { sessions, live } => {
                self.sessions = sessions;
                self.live = live;
                self.prune_scope();
                if self.fixture {
                    if let Some(id) = self
                        .sessions
                        .iter()
                        .map(|session| &session.id)
                        .min()
                        .cloned()
                    {
                        self.select(id);
                    }
                }
                if !self.fixture {
                    let path = std::path::Path::new(&self.service.tmux.support_dir);
                    self.sidebar = SidebarState::load(path);
                }
                self.ready = true;
                self.message = None;
            }
            Update::Catalog { projects, agents } => {
                self.projects = projects;
                self.prune_scope();
                self.enter_project_tool();
                if !agents.contains(&self.draft.agent) {
                    if let Some(agent) = agents.first() {
                        self.draft.select_agent(*agent);
                    }
                }
                self.agents = agents;
            }
            Update::Settings { values, error } => {
                let font_changed =
                    self.settings.values.terminal.font_size != values.terminal.font_size;
                self.settings.values = values;
                self.settings.error = error;
                if font_changed {
                    self.terminal = None;
                    self.attach_terminal();
                }
            }
            Update::Fatal(error) => {
                self.ready = false;
                self.busy = false;
                self.message = Some(error);
            }
            Update::Batch {
                action,
                events,
                sessions,
                live,
            } => {
                if let Some((id, _)) = &self.terminal {
                    let agent = |rows: &[CoreSessionRecord]| {
                        rows.iter()
                            .find(|session| &session.id == id)
                            .map(|row| row.agent)
                    };
                    if agent(&self.sessions) != agent(&sessions) {
                        self.terminal = None;
                    }
                }
                self.sessions = sessions;
                self.live = live;
                self.prune_scope();
                if action
                    .as_ref()
                    .is_some_and(|a| !matches!(a, Action::Capture))
                {
                    self.busy = false;
                }
                let mut created = None;
                let mut deleted = None;
                let mut errors = Vec::new();
                let mut did_start = false;
                let mut restored = false;
                for event in events {
                    match event {
                        Event::SessionCreated { session } if matches!(action, Some(Action::Create)) => created = Some(session.id),
                        Event::SessionStarted { tmux_session: Some(_), .. } => did_start = true,
                        Event::ProcessExited { pane_exit: Some(flotilla_core::runtime::tmux::TmuxPaneExit::Status { code }), .. } => errors.push(format!("Agent exited with status {code}")),
                        Event::SessionRestored { .. } => restored = true,
                        Event::SessionDeleted { session_id } => deleted = Some(session_id),
                        Event::OperationFailed { message, .. } => errors.push(message),
                        Event::RestoreRetryFreshRecommended { .. } => errors.push("The saved agent conversation was not found. Use Restart fresh to begin a new one.".into()),
                        _ => {}
                    }
                }
                if let Some(id) = deleted.as_ref() {
                    if self.focused_session_id.as_ref() == Some(id) {
                        self.focused_session_id = None;
                    }
                    if self.selected.as_ref() == Some(id) {
                        self.show_destination(Destination::Home);
                    }
                    self.marks.remove(&Destination::Session(id.clone()));
                    self.confirmation = None;
                }
                let success = match action {
                    Some(Action::Create) if created.is_some() && did_start => {
                        Some("Session saved and tmux session started.")
                    }
                    Some(Action::Create) if created.is_some() => {
                        Some("Session saved, but agent launch failed.")
                    }
                    Some(Action::Restart) if did_start || restored => Some("Session restarted."),
                    Some(Action::Reattach) if restored => Some("Session reattached."),
                    Some(Action::Delete) if deleted.is_some() => Some("Session deleted."),
                    Some(Action::Handoff) if errors.is_empty() => {
                        Some("Destination started. Checking the resumed conversation…")
                    }
                    Some(Action::SaveSettings) if errors.is_empty() => Some("Settings saved."),
                    Some(Action::Rename) if errors.is_empty() => None,
                    _ => None,
                };
                if matches!(action, Some(Action::SaveSettings)) && !errors.is_empty() {
                    self.settings.error = Some(errors.join(" "));
                }
                if !errors.is_empty() {
                    let mut messages = Vec::new();
                    if let Some(success) = success {
                        messages.push(success.to_owned());
                    }
                    messages.extend(errors);
                    self.message = Some(messages.join(" "));
                } else if let Some(success) = success {
                    self.message = Some(success.into());
                }
                if let Some(id) = created {
                    self.goal = self.issue_draft.take().map_or_else(
                        || TextEdit::new(""),
                        |(_, previous_goal)| {
                            if self.stay_on_create {
                                TextEdit::new("")
                            } else {
                                previous_goal
                            }
                        },
                    );
                    self.draft.clear_goal();
                    if self.stay_on_create {
                        self.stay_on_create = false;
                        self.refocus_goal = true;
                    } else {
                        self.creating = false;
                        self.select(id);
                    }
                } else if matches!(action, Some(Action::Create)) {
                    self.stay_on_create = false;
                }
                if self
                    .selected
                    .as_ref()
                    .is_some_and(|id| !self.live.contains(id))
                {
                    self.terminal = None;
                }
                self.attach_terminal();
            }
        }
    }
}
fn poll(s: &mut AppState, _: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    loop {
        match s.service.updates.try_recv() {
            Ok(update) => {
                let was_creating = s.creating;
                s.apply_update(update);
                if was_creating && !s.creating {
                    s.overlay_origin = None;
                    s.picker = None;
                    if s.terminal.is_some() {
                        tx.focus("session-terminal", true);
                    }
                } else if s.refocus_goal {
                    s.refocus_goal = false;
                    if s.creating {
                        tx.focus("goal", true);
                    }
                }
                changed = true;
            }
            Err(mpsc::TryRecvError::Empty) => break,
            Err(mpsc::TryRecvError::Disconnected) => {
                if !s.fixture && (s.ready || s.busy) {
                    s.ready = false;
                    s.busy = false;
                    s.message = Some("Session worker disconnected".into());
                    changed = true;
                }
                break;
            }
        }
    }
    if let Some((_, terminal)) = &mut s.terminal {
        changed |= terminal.poll::<AppState>(tx);
        if terminal.disconnected() && s.terminal_error.is_none() {
            s.terminal_error = Some(
                terminal
                    .error()
                    .unwrap_or("Terminal disconnected")
                    .to_owned(),
            );
            changed = true;
        }
        tx.wake_after(Duration::from_millis(33));
    }
    changed |= ui::inspector::poll(s);
    changed |= ui::project_issues::poll(s);
    changed |= ui::project_knowledge::poll(s);
    changed |= ui::monaco::poll(s, tx);
    if let Some(rx) = &s.stats_rx {
        match rx.try_recv() {
            Ok(stats) => {
                changed |= s.diff_stats != stats;
                s.diff_stats = stats;
                s.stats_rx = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => s.stats_rx = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    if Instant::now() >= s.next_diff {
        s.next_diff = Instant::now() + Duration::from_secs(3);
        if s.ready && !s.fixture && s.stats_rx.is_none() && !s.sessions.is_empty() {
            let paths: Vec<_> = s
                .sessions
                .iter()
                .filter(|session| !session.is_unreadable)
                .map(|session| (session.id.clone(), session.working_directory.clone()))
                .collect();
            let (send, receive) = mpsc::channel();
            s.stats_rx = Some(receive);
            std::thread::spawn(move || {
                let git = Git::new(None, HashMap::new());
                let mut by_path = HashMap::new();
                let stats = paths
                    .into_iter()
                    .filter_map(|(id, path)| {
                        by_path
                            .entry(path.clone())
                            .or_insert_with(|| git.diff_stat(path).ok())
                            .map(|stat| (id, stat))
                    })
                    .collect();
                let _ = send.send(stats);
            });
        }
        if s.inspector_open {
            s.refresh_diff();
        }
    }
    tx.wake_after(Duration::from_millis(100));
    changed
}
fn is_palette_shortcut(ev: &KeyEvent) -> bool {
    if cfg!(target_os = "macos") {
        ev.is_command('k') && ev.mods.cmd && !ev.mods.ctrl
    } else {
        ev.is_command('k') && ev.mods.ctrl && ev.mods.shift
    }
}

fn on_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.settings.open || s.handoff.is_some() {
        if matches!(ev.key, Key::Escape) || (s.settings.open && ev.is_command(',')) {
            s.dismiss_overlay(tx);
            return true;
        }
        return false;
    }
    if ev.is_command(',') {
        s.open_settings(tx);
        return true;
    }
    if s.palette.open {
        if matches!(ev.key, Key::Escape) || is_palette_shortcut(ev) {
            s.dismiss_overlay(tx);
            true
        } else if matches!(ev.key, Key::Up) {
            ui::palette::move_selection(s, -1);
            true
        } else if matches!(ev.key, Key::Down) {
            ui::palette::move_selection(s, 1);
            true
        } else if matches!(ev.key, Key::Enter) {
            ui::palette::activate_selected(s, tx);
            true
        } else {
            false
        }
    } else if s.creating {
        if matches!(ev.key, Key::Escape) {
            s.dismiss_overlay(tx);
            true
        } else if matches!(ev.key, Key::Enter) && ev.mods.primary() {
            s.create_with_stay(ev.mods.shift);
            true
        } else {
            false
        }
    } else if s.confirmation.is_some() {
        if matches!(ev.key, Key::Escape) {
            s.dismiss_overlay(tx);
            true
        } else {
            false
        }
    } else if is_palette_shortcut(ev) {
        s.open_palette(tx);
        true
    } else if ev.is_command('n') && !ev.mods.shift {
        s.open_create(tx);
        true
    } else if ev.mods.alt && !ev.mods.primary() && !ev.mods.ctrl && !ev.mods.logo && !ev.mods.shift
    {
        let moved = match ev.key {
            Key::Left => s.travel(false),
            Key::Right => s.travel(true),
            _ => false,
        };
        if moved && s.terminal.is_some() {
            tx.focus("session-terminal", true);
        }
        moved
    } else if ev.is_command('s') && !ev.mods.shift && s.save_project_document() {
        true
    } else if ev.is_command('w') {
        s.navigate(Destination::Home);
        true
    } else if (ev.is_command('/') || ev.is_command('f'))
        && tx.focused() != Some(ui::monaco::FOCUS_KEY)
    {
        s.navigator_visible = true;
        tx.focus("search", true);
        true
    } else {
        false
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use flotilla_core::{
        domain::{AgentKind, SessionStatus},
        session::lifecycle::SessionRuntimeConfig,
    };

    fn test_state() -> (AppState, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("rune-main-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = SessionRuntimeConfig::memory_default(&dir);
        cfg.db_path = dir.join("sessions.sqlite").to_string_lossy().into_owned();
        (
            AppState::with_service(SessionService::start_with_config(cfg)),
            dir,
        )
    }

    #[test]
    fn aligns_changes_without_losing_unpaired_lines() {
        let lines = [" context", "-old", "-extra", "+new", " tail"].map(str::to_owned);
        assert_eq!(
            ui::inspector::side_by_side(&lines),
            vec![
                (" context".into(), " context".into()),
                ("-old".into(), "+new".into()),
                ("-extra".into(), "".into()),
                (" tail".into(), " tail".into())
            ]
        );
    }

    fn test_record(
        id: &str,
        title: &str,
        dir: &std::path::Path,
        status: Option<SessionStatus>,
    ) -> CoreSessionRecord {
        CoreSessionRecord {
            id: id.into(),
            title: title.into(),
            goal: "Goal".into(),
            agent: AgentKind::CodexCli,
            model: None,
            effort: None,
            project_id: None,
            working_directory: dir.to_string_lossy().into_owned(),
            worktree: None,
            status,
            waiting_reason: None,
            status_changed_at_unix_ms: None,
            kanban_column_id: None,
            workflow_stage: None,
            starting_mode: flotilla_core::domain::SessionMode::Act,
            agent_session_id: None,
            native_transcript_path: None,
            pending_handoff: None,
            linked_issue: None,
            terminal_scrollback: Vec::new(),
            created_at_unix_ms: 1000,
            last_active_at_unix_ms: 1000,
            is_unreadable: false,
            unreadable_reason: None,
        }
    }

    #[test]
    fn selection_survives_status_refresh_and_failed_delete_preserves_state() {
        let (mut state, dir) = test_state();
        let s1 = test_record("s1", "First", &dir, Some(SessionStatus::Working));
        let s2 = test_record("s2", "Second", &dir, None);
        state.apply_update(Update::Ready {
            sessions: vec![s1.clone(), s2.clone()],
            live: HashSet::new(),
        });
        state.select("s1".into());
        assert_eq!(state.selected.as_deref(), Some("s1"));

        // Status refresh updates session status without losing selection.
        let mut s1_waiting = s1.clone();
        s1_waiting.status = Some(SessionStatus::WaitingForInput);
        state.apply_update(Update::Batch {
            action: None,
            events: vec![],
            sessions: vec![s1_waiting, s2.clone()],
            live: HashSet::new(),
        });
        assert_eq!(state.selected.as_deref(), Some("s1"));
        assert_eq!(
            state.sessions.iter().find(|s| s.id == "s1").unwrap().status,
            Some(SessionStatus::WaitingForInput)
        );

        // Failed delete surfaces error and preserves selected session.
        state.apply_update(Update::Batch {
            action: Some(Action::Delete),
            events: vec![Event::OperationFailed {
                operation: "delete_session".into(),
                session_id: Some("s1".into()),
                message: "database is locked".into(),
            }],
            sessions: vec![s1, s2],
            live: HashSet::new(),
        });
        assert_eq!(state.selected.as_deref(), Some("s1"));
        assert!(state
            .message
            .as_deref()
            .unwrap_or("")
            .contains("database is locked"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_skips_a_deleted_session_and_new_navigation_discards_forward() {
        let fleet = flotilla_core::present::fixture::load(fixture_bytes("mixed-statuses").unwrap())
            .unwrap();
        let project_id = fleet.projects[0].id.clone();
        let session_id = fleet.sessions[0].id.clone();
        let mut state = AppState::with_service(SessionService::fixture(fleet));
        state.fixture = true;
        while let Ok(update) = state.service.updates.try_recv() {
            state.apply_update(update);
        }
        state.navigate(Destination::Project(project_id.clone()));
        state.select(session_id.clone());
        assert!(state.travel(false));
        assert_eq!(state.destination, Destination::Project(project_id.clone()));
        state.sessions.retain(|row| row.id != session_id);
        assert!(!state.travel(true));
        assert!(state.travel(false));
        assert_eq!(state.destination, Destination::Home);
        assert!(state.history_entry(true).is_some());
        state.navigate(Destination::ProjectTool(
            project_id,
            ui::shell::ProjectTool::Git,
        ));
        assert!(!state.travel(true));
    }

    #[test]
    fn palette_shortcut_preserves_pty_ctrl_k() {
        let mut ctrl_k = KeyEvent::from(Key::Command('k'));
        ctrl_k.mods.cmd = false;
        ctrl_k.mods.ctrl = true;
        assert!(!is_palette_shortcut(&ctrl_k));

        let mut ctrl_shift_k = KeyEvent::from(Key::Command('k'));
        ctrl_shift_k.mods.ctrl = true;
        ctrl_shift_k.mods.shift = true;
        if !cfg!(target_os = "macos") {
            assert!(is_palette_shortcut(&ctrl_shift_k));
        }

        let mut cmd_shift_k = KeyEvent::from(Key::Command('k'));
        cmd_shift_k.mods.cmd = true;
        cmd_shift_k.mods.shift = true;
        if cfg!(target_os = "macos") {
            assert!(is_palette_shortcut(&cmd_shift_k));
            let mut cmd_k = KeyEvent::from(Key::Command('k'));
            cmd_k.mods.cmd = true;
            assert!(is_palette_shortcut(&cmd_k));
        }
    }

    #[test]
    fn launcher_stay_and_failed_launch_preserve_draft() {
        let (mut state, dir) = test_state();
        let s_existing = test_record("s-existing", "Existing", &dir, Some(SessionStatus::Working));
        state.apply_update(Update::Ready {
            sessions: vec![s_existing.clone()],
            live: HashSet::new(),
        });
        state.select("s-existing".into());

        state.creating = true;
        state.directory = TextEdit::new(dir.to_string_lossy().into_owned());
        state.goal = TextEdit::new("First task");
        state.draft.select_agent(AgentKind::CodexCli);
        state.draft.model = Some("gpt-5".into());
        state.draft.new_worktree = true;
        state.draft.mode = flotilla_core::domain::SessionMode::Plan;
        state.stay_on_create = true;

        // Failed launch keeps modal open and preserves draft and goal.
        state.apply_update(Update::Batch {
            action: Some(Action::Create),
            events: vec![Event::OperationFailed {
                operation: "create_session".into(),
                session_id: None,
                message: "worktree failed".into(),
            }],
            sessions: vec![s_existing.clone()],
            live: HashSet::new(),
        });
        assert!(state.creating);
        assert_eq!(state.goal.text, "First task");
        assert_eq!(state.draft.agent, AgentKind::CodexCli);
        assert_eq!(state.draft.model.as_deref(), Some("gpt-5"));
        assert!(state.draft.new_worktree);
        assert!(state
            .message
            .as_deref()
            .unwrap_or("")
            .contains("worktree failed"));

        // Launch & Stay keeps modal open, clears goal, preserves draft, and keeps selection.
        state.stay_on_create = true;
        let s_new = test_record("s-new", "First task", &dir, Some(SessionStatus::Working));
        state.apply_update(Update::Batch {
            action: Some(Action::Create),
            events: vec![
                Event::SessionCreated {
                    session: s_new.clone(),
                },
                Event::SessionStarted {
                    session_id: "s-new".into(),
                    tmux_session: Some("flotilla-s-new".into()),
                },
            ],
            sessions: vec![s_existing, s_new],
            live: HashSet::from(["s-new".into()]),
        });
        assert!(state.creating);
        assert_eq!(state.goal.text, "");
        assert_eq!(state.draft.agent, AgentKind::CodexCli);
        assert_eq!(state.draft.model.as_deref(), Some("gpt-5"));
        assert!(state.draft.new_worktree);
        assert_eq!(state.draft.mode, flotilla_core::domain::SessionMode::Act);
        assert_eq!(state.selected.as_deref(), Some("s-existing"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn palette_filtering_and_command_availability() {
        let fleet = flotilla_core::present::fixture::load(fixture_bytes("mixed-statuses").unwrap())
            .unwrap();
        let session_id = fleet.sessions[0].id.clone();
        let session_title = fleet.sessions[0].title.clone();
        let mut state = AppState::with_service(SessionService::fixture(fleet));
        state.fixture = true;
        while let Ok(update) = state.service.updates.try_recv() {
            state.apply_update(update);
        }

        // With no project context, project-scoped commands are disabled.
        state.navigate(Destination::Home);
        let items = ui::palette::entries(&state);
        let open_git = items
            .iter()
            .find(|item| item.key == "palette-command-open-git")
            .unwrap();
        assert!(!open_git.enabled);

        // Selecting a session in a project enables project-scoped commands.
        state.select(session_id.clone());
        let items = ui::palette::entries(&state);
        let open_git = items
            .iter()
            .find(|item| item.key == "palette-command-open-git")
            .unwrap();
        assert!(open_git.enabled);

        // Filtering finds the session by title with its reserved widget key.
        state.palette.query = TextEdit::new(&session_title);
        let filtered = ui::palette::entries(&state);
        assert!(filtered
            .iter()
            .any(|item| item.key == format!("palette-session-{session_id}")));

        // Filtering to "New session" exposes the launcher command.
        state.palette.query = TextEdit::new("New session");
        let new_session = ui::palette::entries(&state);
        assert!(new_session
            .iter()
            .any(|item| item.key == "palette-command-new-session"));
    }

    #[test]
    fn fleet_scope_and_membership_survive_presentation_switches() {
        let fleet = flotilla_core::present::fixture::load(fixture_bytes("mixed-statuses").unwrap())
            .unwrap();
        let project_id = fleet.projects[0].id.clone();
        let first_session_id = fleet.sessions[0].id.clone();
        let mut state = AppState::with_service(SessionService::fixture(fleet));
        state.fixture = true;
        while let Ok(update) = state.service.updates.try_recv() {
            state.apply_update(update);
        }

        // Focusing a session remembers it for Focus presentation inside collections.
        state.select(first_session_id.clone());
        assert_eq!(
            state.focused_session_id.as_deref(),
            Some(first_session_id.as_str())
        );

        // Enter AllSessions in Grid, scope to a project, and toggle grid membership.
        state.navigate(Destination::AllSessions);
        state.set_presentation(ui::shell::Presentation::Grid);
        state.set_session_group(FleetGroup::Project(project_id.clone()));
        state.toggle_grid_membership(&first_session_id);
        assert_eq!(
            state.active_project().map(|project| project.id.as_str()),
            Some(project_id.as_str())
        );
        assert!(state
            .scoped_sessions()
            .iter()
            .all(|session| session.project_id.as_ref() == Some(&project_id)));

        // Switch Grid -> Board -> Focus -> Grid and verify group, membership, and focus survive.
        state.set_presentation(ui::shell::Presentation::Board);
        assert_eq!(state.session_group, FleetGroup::Project(project_id.clone()));
        assert_eq!(state.grid_membership, vec![first_session_id.clone()]);

        state.set_presentation(ui::shell::Presentation::Focus);
        assert_eq!(state.selected.as_deref(), Some(first_session_id.as_str()));
        assert_eq!(state.session_group, FleetGroup::Project(project_id.clone()));
        assert_eq!(state.grid_membership, vec![first_session_id.clone()]);

        state.set_presentation(ui::shell::Presentation::Grid);
        assert_eq!(state.session_group, FleetGroup::Project(project_id.clone()));
        assert_eq!(state.grid_membership, vec![first_session_id.clone()]);

        // SmartList + General composes both filters and clears project context.
        state.navigate(Destination::SmartList(FleetSmartList::NeedsYou));
        state.set_session_group(FleetGroup::General);
        assert!(state.active_project().is_none());
        assert!(state.scoped_sessions().iter().all(|session| {
            !state
                .projects
                .iter()
                .any(|project| Some(&project.id) == session.project_id.as_ref())
                && matches!(
                    session.status,
                    Some(SessionStatus::WaitingForInput | SessionStatus::Crashed)
                )
        }));

        // Deleting the active project resets the group to All; deleting a session prunes membership.
        state.set_session_group(FleetGroup::Project("removed-project".into()));
        state.apply_update(Update::Catalog {
            projects: state.projects.clone(),
            agents: state.agents.clone(),
        });
        assert_eq!(state.session_group, FleetGroup::All);

        state.apply_update(Update::Batch {
            action: Some(Action::Delete),
            events: vec![Event::SessionDeleted {
                session_id: first_session_id.clone(),
            }],
            sessions: state
                .sessions
                .iter()
                .filter(|session| session.id != first_session_id)
                .cloned()
                .collect(),
            live: HashSet::new(),
        });
        assert!(!state.grid_membership.contains(&first_session_id));
    }

    #[test]
    fn settings_overlay_and_handoff_menu_render_and_restore_focus() {
        let fleet = flotilla_core::present::fixture::load(fixture_bytes("mixed-statuses").unwrap())
            .unwrap();
        let mut state = AppState::with_service(SessionService::fixture(fleet));
        state.fixture = true;
        while let Ok(update) = state.service.updates.try_recv() {
            state.apply_update(update);
        }
        let mut rt =
            rune::Runtime::new(state, ui::view, (1280.0, 820.0), rune::Env::new(true, 1.0));
        let _ = rt.frame(0.0);
        rt.update(|_, tx| tx.focus("session-handoff", true));
        let _ = rt.frame(0.0);

        let mut cmd_comma = KeyEvent::from(Key::Command(','));
        cmd_comma.mods.cmd = true;
        let mut handled = false;
        rt.update(|s, tx| handled = on_key(s, &cmd_comma, tx));
        assert!(handled);
        assert!(rt.state.settings.open);
        let _ = rt.frame(0.0);
        let mut focused = None;
        rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
        assert_eq!(focused.as_deref(), Some("settings-search"));

        let esc = KeyEvent::from(Key::Escape);
        rt.update(|s, tx| handled = on_key(s, &esc, tx));
        assert!(handled);
        assert!(!rt.state.settings.open);
        let _ = rt.frame(0.0);
        rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
        assert_eq!(focused.as_deref(), Some("session-handoff"));

        let claude_id = rt
            .state
            .sessions
            .iter()
            .find(|s| s.agent == AgentKind::ClaudeCode)
            .expect("fixture has a Claude session")
            .id
            .clone();
        rt.update(|s, tx| {
            s.remember_overlay_focus(tx);
            s.handoff = Some(claude_id);
            tx.focus("session-handoff-close", true);
        });
        let _ = rt.frame(0.0);
        rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
        assert_eq!(focused.as_deref(), Some("session-handoff-close"));
        rt.update(|s, tx| handled = on_key(s, &esc, tx));
        assert!(handled);
        assert!(rt.state.handoff.is_none());
        let _ = rt.frame(0.0);
        rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
        assert_eq!(focused.as_deref(), Some("session-handoff"));
    }
}
fn on_ime(s: &mut AppState, ime: &Ime, tx: &mut Tx) -> bool {
    if ui::monaco::ime(s, ime, tx) {
        return true;
    }
    if s.settings.open || s.handoff.is_some() || tx.focused() != Some("session-terminal") {
        return false;
    }
    match ime {
        Ime::Commit(text) => {
            if let Some((_, terminal)) = &mut s.terminal {
                terminal.commit_ime(text);
            }
            true
        }
        Ime::Preedit(text, ..) => {
            if let Some((_, terminal)) = &mut s.terminal {
                terminal.set_preedit(text);
            }
            true
        }
        Ime::Enabled | Ime::Disabled => {
            if let Some((_, terminal)) = &mut s.terminal {
                terminal.set_preedit("");
            }
            true
        }
        _ => false,
    }
}

fn main() {
    let mut args: Vec<_> = std::env::args().skip(1).collect();
    let fixture = if let Some(position) = args.iter().position(|arg| arg == "--fixture") {
        if position + 1 == args.len() {
            eprintln!("--fixture requires a fleet name");
            std::process::exit(2);
        }
        let name = args.remove(position + 1);
        args.remove(position);
        match fixture_bytes(&name)
            .ok_or_else(|| format!("Unknown fleet fixture: {name}"))
            .and_then(flotilla_core::present::fixture::load)
        {
            Ok(fleet) => Some(fleet),
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(2);
            }
        }
    } else {
        None
    };
    rune::App::new(AppSpec::<AppState> {
        poll: Some(poll),
        setup: Some(|state, waker| state.assets = Some(ui::Assets::new(waker))),
        fonts: flotilla_rune_mvp::theme::FONTS,
        min_size: Some((
            flotilla_rune_mvp::theme::layout::shell::MIN_WIDTH,
            flotilla_rune_mvp::theme::layout::shell::MIN_HEIGHT,
        )),
        ..AppSpec::new("Flotilla", (1280.0, 820.0), AppState::default, ui::view)
    })
    .init(move || match fixture {
        Some(fleet) => {
            let mut state = AppState::with_service(SessionService::fixture(fleet));
            state.fixture = true;
            state
        }
        None => AppState::default(),
    })
    .args(args)
    .on_key_capture(on_key)
    .on_ime(on_ime)
    .run();
}
