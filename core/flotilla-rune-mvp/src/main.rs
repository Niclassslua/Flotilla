#![forbid(unsafe_code)]
mod api;
mod desktop;
mod ui;
include!(concat!(env!("OUT_DIR"), "/fixtures.rs"));
use api::{Action, Request, SessionService, Update};
use flotilla_core::{
    core::Event,
    domain::{AgentKind, SessionStatus},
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
    Delete { id: String, remove_worktree: bool },
    RestartFresh(String),
    DiscardChange { target: ui::inspector::Target, path: String, untracked: bool },
    ProjectDiscard { project_id: String, path: String, untracked: bool },
    ProjectFile { root: String, operation: ui::project_files::FileOperation },
}

impl Confirmation {
    /// Seeds the worktree choice from Settings ▸ Git, like the Mac sheet; the dialog still confirms.
    fn delete(s: &AppState, id: String) -> Self {
        let remove_worktree = s.settings.values.git.worktree_on_session_delete
            == flotilla_core::settings::CoreWorktreeOnSessionDelete::Remove;
        Self::Delete { id, remove_worktree }
    }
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
    ProjectGitContext(String, ui::project_overview::GitContext),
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
    session_actions: Option<String>,
    fixture: bool,
    fixture_appearance: Option<flotilla_core::settings::CoreAppearanceMode>,
    live: HashSet<String>,
    terminals: HashMap<String, Terminal>,
    terminal_errors: HashMap<String, String>,
    exited_sessions: HashMap<String, Option<i32>>,
    sessions: Vec<CoreSessionRecord>,
    selected: Option<String>,
    focused_session_id: Option<String>,
    destination: Destination,
    presentation: ui::shell::Presentation,
    session_group: FleetGroup,
    grid_membership: Vec<String>,
    grid: ui::grid::GridState,
    board: ui::board::BoardState,
    ci_needs_you: HashSet<String>,
    checks: ui::inspector_checks::Checks,
    back: Vec<Destination>,
    forward: Vec<Destination>,
    marks: HashSet<Destination>,
    navigator_visible: bool,
    /// Dragged by the navigator's trailing edge; saved to `navigator-width.json`.
    navigator_width: f32,
    /// Measured Focus bar width; 0 until the first layout.
    focus_bar_width: f32,
    projects: Vec<CoreProjectRecord>,
    agents: Vec<AgentKind>,
    tools: ui::tools::Tools,
    models: ui::models::ModelCatalog,
    draft: SessionDraft,
    sidebar: SidebarState,
    sidebar_disclosure_menu: bool,
    assets: Option<ui::Assets>,
    inspector_open: bool,
    inspector_tab: ui::inspector::Tab,
    show_output_sessions: HashSet<String>,
    /// A pop-up menu Rune hands over where it has no native ones (Linux).
    popup_menu: Option<rune::PopupMenuRequest>,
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
    attachments: Vec<ui::create::Attachment>,
    pending_attachment_session: Option<String>,
    launcher_issues: ui::create::LauncherIssuePicker,
    ready: bool,
    busy: bool,
    confirmation: Option<Confirmation>,
    palette: ui::palette::PaletteState,
    overlay_origin: Option<Option<String>>,
    message: Option<String>,
    changes: ui::inspector::Changes,
    branches: ui::inspector_branches::BranchesState,
    log: ui::inspector_log::LogState,
    home: ui::home::Home,
    screenshots: ui::screenshots::ScreenshotPanel,
    project_identity: Option<ui::project_identity::Draft>,
    sharing: ui::share::Sharing,
    project_overview: ui::project_overview::Overview,
    project_git: HashMap<String, ui::project_git::ProjectGitState>,
    review: ui::review::ReviewState,
    project_files: HashMap<String, ui::project_files::Files>,
    project_issues: HashMap<String, ui::project_issues::Issues>,
    project_knowledge: HashMap<(String, KnowledgeKind), ui::project_knowledge::Knowledge>,
    issue_draft: Option<(CoreIssueLinkRecord, TextEdit)>,
    monaco: ui::monaco::Monaco,
    keep_awake: desktop::KeepAwake,
    window_active: bool,
    onboarding: ui::onboarding::Onboarding,
    companion: ui::companion::CompanionUi,
}
impl Default for AppState {
    fn default() -> Self {
        Self::with_service(SessionService::start())
    }
}
impl AppState {
    fn with_service(service: SessionService) -> Self {
        let support_path = std::path::Path::new(&service.tmux.support_dir).to_path_buf();
        let mut grid = ui::grid::GridState::default();
        grid.load(&support_path);
        Self {
            settings: ui::settings::SettingsState::new(
                flotilla_core::settings::CoreAppSettings::default_with_worktree_dir(
                    &support_path
                        .join("worktrees")
                        .to_string_lossy(),
                ),
            ),
            handoff: None,
            session_actions: None,
            keep_awake: desktop::KeepAwake::default(),
            window_active: true,
            onboarding: ui::onboarding::Onboarding::default(),
            companion: ui::companion::CompanionUi::default(),
            service,
            fixture: false,
            fixture_appearance: None,
            live: HashSet::new(),
            terminals: HashMap::new(),
            terminal_errors: HashMap::new(),
            exited_sessions: HashMap::new(),
            sessions: Vec::new(),
            selected: None,
            focused_session_id: None,
            destination: Destination::Home,
            presentation: ui::shell::Presentation::default(),
            session_group: FleetGroup::default(),
            grid_membership: Vec::new(),
            grid,
            board: ui::board::BoardState::default(),
            ci_needs_you: HashSet::new(),
            checks: ui::inspector_checks::Checks::default(),
            back: Vec::new(),
            forward: Vec::new(),
            marks: HashSet::new(),
            navigator_visible: true,
            navigator_width: flotilla_rune_mvp::theme::layout::shell::NAVIGATOR_WIDTH,
            focus_bar_width: 0.0,
            projects: Vec::new(),
            agents: Vec::new(),
            tools: ui::tools::Tools::scan(),
            models: ui::models::ModelCatalog::default(),
            draft: SessionDraft::modal(),
            sidebar: SidebarState::default(),
            sidebar_disclosure_menu: false,
            assets: None,
            inspector_open: false,
            inspector_tab: ui::inspector::Tab::default(),
            show_output_sessions: HashSet::new(),
            popup_menu: None,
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
            attachments: Vec::new(),
            pending_attachment_session: None,
            launcher_issues: ui::create::LauncherIssuePicker::default(),
            ready: false,
            busy: false,
            confirmation: None,
            palette: ui::palette::PaletteState::default(),
            overlay_origin: None,
            message: Some("Opening session storage…".into()),
            changes: ui::inspector::Changes::default(),
            branches: ui::inspector_branches::BranchesState::default(),
            log: ui::inspector_log::LogState::default(),
            home: ui::home::Home::default(),
            screenshots: Default::default(),
            project_identity: None,
            sharing: Default::default(),
            project_overview: ui::project_overview::Overview::default(),
            project_git: HashMap::new(),
            review: ui::review::ReviewState::default(),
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
        if let Request::Restart { id, .. } = &request {
            self.terminals.remove(id);
            self.terminal_errors.remove(id);
        }
        if let Request::Reattach { id } = &request {
            if self.terminals.get(id).is_some_and(Terminal::disconnected) {
                self.terminals.remove(id);
            }
            self.terminal_errors.remove(id);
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
        if self.busy || !self.ready || self.fixture {
            return;
        }
        let session_id = uuid::Uuid::new_v4().to_string();
        let directory = ui::create::attachment_directory(&self.service.tmux.support_dir, &session_id).unwrap();
        let goal = ui::create::goal_with_attachments(&self.goal.text, &self.attachments, &directory);
        let mut input = match self.draft.launch(&self.directory.text, &goal) {
            Ok(input) => input,
            Err(error) => {
                self.stay_on_create = false;
                self.message = Some(error);
                return;
            }
        };
        match ui::create::save_clipboard_images(&self.attachments, &directory) {
            Ok(true) => {
                input.id = Some(session_id.clone());
                self.pending_attachment_session = Some(session_id);
            }
            Ok(false) => {}
            Err(error) => {
                self.stay_on_create = false;
                self.message = Some(format!("Could not save attachments: {error}"));
                return;
            }
        }
        let request = match &self.issue_draft {
            Some((issue, _)) => Request::CreateLinked(input, issue.clone()),
            None => Request::Create(input),
        };
        self.request(request);
        if !self.busy && self.pending_attachment_session.take().is_some() {
            let _ = std::fs::remove_dir_all(directory);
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
            self.attachments.clear();
            self.launcher_issues = ui::create::LauncherIssuePicker::default();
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

    /// The launcher with `goal` filled in (Mac `.createSession(initialGoal:)`).
    pub(crate) fn open_create_with_goal(&mut self, goal: &str, tx: &mut Tx) {
        let was_creating = self.creating;
        self.open_create(tx);
        if !was_creating && self.creating {
            self.goal = TextEdit::new(goal);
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
                    Confirmation::Delete { .. } => "cancel-delete-session",
                    Confirmation::RestartFresh(_) => "cancel-restart-fresh-session",
                    Confirmation::DiscardChange { .. } | Confirmation::ProjectDiscard { .. } => "cancel-discard-change",
                    Confirmation::ProjectFile { operation, .. } => operation.focus_key(),
                },
                true,
            );
            self.confirmation = Some(confirmation);
        }
    }

    fn dismiss_overlay(&mut self, tx: &mut Tx) {
        if matches!(&self.confirmation, Some(Confirmation::ProjectFile { root, .. }) if ui::project_files::operation_pending(self, root)) {
            return;
        }
        if !self.busy {
            self.creating = false;
            if let Some((_, previous_goal)) = self.issue_draft.take() {
                self.goal = previous_goal;
            }
            self.stay_on_create = false;
            self.confirmation = None;
            self.palette.open = false;
            self.settings.open = false;
            self.review.open = false;
            self.handoff = None;
            self.session_actions = None;
            self.project_identity = None;
            self.sharing.close();
            self.screenshots.close_preview();
            self.home.grid.close_gallery();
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
            if self.selected_terminal().is_some() {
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
                if self.selected_terminal().is_some() {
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
            Destination::Project(id)
            | Destination::ProjectTool(id, _)
            | Destination::ProjectGitContext(id, _) => Some(id),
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
            Destination::Project(id)
            | Destination::ProjectTool(id, _)
            | Destination::ProjectGitContext(id, _) => SessionScope {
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
        self.grid.picker = None;
        self.board.context_menu = None;
        self.board.drag = None;
        if self.destination.is_collection() && !self.fixture {
            self.attach_terminals();
        }
    }

    pub(crate) fn toggle_presentation(&mut self, presentation: ui::shell::Presentation) {
        if self.destination.is_collection() && self.presentation == presentation {
            self.set_presentation(ui::shell::Presentation::Focus);
        } else {
            if !self.destination.is_collection() {
                self.navigate(Destination::AllSessions);
            }
            self.set_presentation(presentation);
        }
    }

    #[allow(dead_code)]
    pub(crate) fn toggle_grid_membership(&mut self, session_id: &str) {
        ui::grid::toggle_membership(self, session_id);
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
            Destination::Project(id)
            | Destination::ProjectTool(id, _)
            | Destination::ProjectGitContext(id, _) => {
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
                Destination::ProjectTool(id, _) | Destination::ProjectGitContext(id, _) => {
                    Destination::Project(id.clone())
                }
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

    /// The environment for a commit Flotilla makes on behalf of `session_id`, so it is
    /// attributed like the agent's own (Mac `commitEnvironment(for:)`). Empty when there is
    /// no such session or attribution can't be prepared.
    pub(crate) fn commit_environment(&self, session_id: Option<&str>) -> HashMap<String, String> {
        let Some(session) = session_id.and_then(|id| self.sessions.iter().find(|s| s.id == id)) else {
            return HashMap::new();
        };
        flotilla_core::git::attribution::environment(
            std::path::Path::new(&self.service.tmux.support_dir),
            &self.settings.values,
            session,
            &std::env::vars().collect(),
        )
        .unwrap_or_default()
    }

    /// Mac `deleteLocalRecords`: the store's records and every spooled event not yet ingested.
    pub(crate) fn delete_attribution_records(&self) -> Result<(), String> {
        let support = std::path::Path::new(&self.service.tmux.support_dir);
        let store = flotilla_core::store::CoreSessionStore::open_path(&support.join("sessions.sqlite"))
            .map_err(|error| error.to_string())?;
        flotilla_core::git::attribution::delete_local_records(&store, support).map_err(|error| error.to_string())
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
            Destination::Home
            | Destination::Project(_)
            | Destination::ProjectTool(_, _)
            | Destination::ProjectGitContext(_, _) => None,
        };
        if let Destination::ProjectTool(id, ui::shell::ProjectTool::Git) | Destination::ProjectGitContext(id, _) = &self.destination {
            let stays = matches!(&destination, Destination::ProjectTool(next, ui::shell::ProjectTool::Git) | Destination::ProjectGitContext(next, _) if next == id);
            if !stays {
                let id = id.clone();
                ui::project_git::leave(self, &id);
            }
        }
        self.destination = destination;
        self.enter_project_tool();
        self.rename_session = None;
        self.grid.picker = None;
        if !self.fixture {
            self.attach_terminals();
        }
        let Some(id) = self.selected.clone().filter(|_| !self.fixture) else {
            return;
        };
        if let Err(error) = self.service.send(Request::Capture { id: id.clone() }) {
            self.message = Some(error);
        }
        if self.inspector_open {
            self.refresh_diff();
        }
    }

    fn enter_project_tool(&mut self) {
        use ui::shell::ProjectTool;
        let (id, tool, context) = match &self.destination {
            Destination::ProjectTool(id, tool) => (id.clone(), *tool, None),
            Destination::ProjectGitContext(id, ctx) => {
                (id.clone(), ProjectTool::Git, Some(ctx.clone()))
            }
            _ => return,
        };
        let Some(project) = self
            .projects
            .iter()
            .find(|project| project.id == id)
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
            ProjectTool::Git => {
                ui::project_git::enter(self, &project.id, &project.root_path, context.as_ref())
            }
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
        ui::inspector_branches::refresh(self);
        ui::inspector_log::refresh(self);
    }

    pub(crate) fn selected_terminal(&self) -> Option<&Terminal> {
        self.selected
            .as_deref()
            .and_then(|id| self.terminals.get(id))
    }

    pub(crate) fn focused_terminal(&self, focused_key: Option<&str>) -> Option<&Terminal> {
        let id = if focused_key == Some("session-terminal") {
            self.selected.as_deref()?
        } else {
            ui::grid::session_id_for_terminal_key(focused_key)?
        };
        self.terminals.get(id)
    }

    fn focused_terminal_mut(&mut self, focused_key: Option<&str>) -> Option<&mut Terminal> {
        let id = if focused_key == Some("session-terminal") {
            self.selected.clone()?
        } else {
            ui::grid::session_id_for_terminal_key(focused_key)?.to_owned()
        };
        self.terminals.get_mut(&id)
    }

    pub(crate) fn attach_terminals(&mut self) {
        if self.fixture {
            return;
        }
        let targets: Vec<String> = if self.destination.is_collection()
            && self.presentation == ui::shell::Presentation::Grid
        {
            ui::grid::visible_sessions(self)
                .into_iter()
                .map(|row| row.id.clone())
                .collect()
        } else {
            self.selected.iter().cloned().collect()
        };
        for id in targets {
            if !self.live.contains(&id) || self.terminals.contains_key(&id) {
                continue;
            }
            match Terminal::attach_with_font(
                &id,
                &self.service.tmux,
                &self.service.tmux_executable,
                self.settings.values.terminal.font_size as f32,
            ) {
                Ok(terminal) => {
                    self.terminals.insert(id.clone(), terminal);
                    self.terminal_errors.remove(&id);
                }
                Err(error) => {
                    self.terminal_errors.insert(id, error);
                }
            }
        }
    }
    fn apply_update(&mut self, update: Update) {
        match update {
            Update::Ready { sessions, live } => {
                self.sessions = sessions;
                self.live = live;
                self.prune_scope();
                ui::review::sync_session_status(self);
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
                    if let Some(width) = ui::sidebar::load_width(path) {
                        self.navigator_width = width;
                    }
                    self.home.load_widgets(path);
                    self.board.load_order(path);
                }
                self.ready = true;
                self.message = None;
                ui::onboarding::present_if_needed(self);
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
                    self.terminals.clear();
                    self.attach_terminals();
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
                let agent = |rows: &[CoreSessionRecord], id: &str| {
                    rows.iter()
                        .find(|session| session.id == id)
                        .map(|row| row.agent)
                };
                let old_sessions = &self.sessions;
                self.terminals
                    .retain(|id, _| agent(old_sessions, id) == agent(&sessions, id));
                self.sessions = sessions;
                self.live = live;
                self.prune_scope();
                ui::review::sync_session_status(self);
                if action
                    .as_ref()
                    .is_some_and(|a| !matches!(a, Action::Capture))
                {
                    self.busy = false;
                }
                if let Some(Action::DeliverCiFix(id)) = &action {
                    let error = events.iter().find_map(|event| match event {
                        Event::OperationFailed {
                            operation,
                            session_id,
                            message,
                        } if operation == "deliver_message" && session_id.as_ref() == Some(id) => {
                            Some(message.clone())
                        }
                        _ => None,
                    });
                    ui::inspector_checks::delivered(self, id, error);
                }
                let mut created = None;
                let mut imported = 0;
                let mut deleted = None;
                let mut errors = Vec::new();
                let mut did_start = false;
                let mut restored = false;
                for event in events {
                    match event {
                        Event::SessionCreated { session } if matches!(action, Some(Action::Create)) => created = Some(session.id),
                        Event::ProjectSaved { project } => {
                            if let Some(current) = self.projects.iter_mut().find(|row| row.id == project.id) {
                                *current = project;
                            } else {
                                self.projects.push(project);
                            }
                            if matches!(action, Some(Action::ImportProject | Action::ImportWorkspace)) {
                                self.home.finish_import();
                                imported += 1;
                            }
                        }
                        Event::SessionStarted { session_id, tmux_session: Some(_) } => {
                            self.exited_sessions.remove(&session_id);
                            self.show_output_sessions.remove(&session_id);
                            // A phone can restart a session whose old terminal is still open here.
                            self.terminals.remove(&session_id);
                            self.terminal_errors.remove(&session_id);
                            did_start = true;
                        },
                        Event::SessionRestored { ref session_id, .. } => {
                            self.exited_sessions.remove(session_id);
                            self.show_output_sessions.remove(session_id);
                            restored = true;
                        },
                        Event::ProcessExited { session_id, pane_exit } => {
                            let code = match pane_exit {
                                Some(flotilla_core::runtime::tmux::TmuxPaneExit::Status { code }) => Some(code),
                                _ => None,
                            };
                            self.exited_sessions.insert(session_id, code);
                        },
                        Event::SessionDeleted { session_id } => {
                            self.exited_sessions.remove(&session_id);
                            self.show_output_sessions.remove(&session_id);
                            deleted = Some(session_id);
                        },
                        Event::OperationFailed { operation, .. }
                            if operation == "deliver_message" && matches!(action, Some(Action::DeliverCiFix(_))) => {}
                        Event::OperationFailed { message, .. } => errors.push(message),
                        Event::RestoreRetryFreshRecommended { .. } => errors.push("The saved agent conversation was not found. Use Restart fresh to begin a new one.".into()),
                        Event::WaitingNotificationRequested { session_id, .. } => {
                            let prefs = &self.settings.values.notifications;
                            if prefs.waiting_for_input_enabled && desktop::should_deliver(prefs, self.window_active) {
                                if let Some(session) = self.sessions.iter().find(|row| row.id == session_id) {
                                    desktop::notify("Needs Your Input", &format!("{} is waiting for a response.", session.title));
                                }
                            }
                        }
                        Event::StatusChanged { session_id, from, to: SessionStatus::ReadyForReview, finished: true, .. }
                            if from != Some(SessionStatus::ReadyForReview) => {
                            let prefs = &self.settings.values.notifications;
                            if prefs.finished_enabled && desktop::should_deliver(prefs, self.window_active) {
                                if let Some(session) = self.sessions.iter().find(|row| row.id == session_id) {
                                    desktop::notify("Session Finished", &format!("{} has finished.", session.title));
                                }
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(id) = deleted.as_ref() {
                    if let Some(path) = ui::create::attachment_directory(&self.service.tmux.support_dir, id) {
                        let _ = std::fs::remove_dir_all(path);
                    }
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
                    Some(Action::ImportProject) if imported > 0 => Some("Project added."),
                    Some(Action::ImportWorkspace) if imported == 1 => Some("One project imported."),
                    Some(Action::ImportWorkspace) if imported > 1 => Some("Projects imported."),
                    Some(Action::SaveProjectIdentity) if errors.is_empty() => {
                        self.project_identity = None;
                        Some("Project identity saved.")
                    }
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
                    Some(Action::DeliverReview) if errors.is_empty() => {
                        Some("Review comments sent to session.")
                    }
                    Some(Action::Rename) if errors.is_empty() => None,
                    Some(Action::StartShared) if errors.is_empty() => Some("Shared session taken over."),
                    _ => None,
                };
                if matches!(action, Some(Action::SaveProjectIdentity)) && !errors.is_empty() {
                    if let Some(draft) = &mut self.project_identity {
                        draft.error = Some(errors.join(" "));
                    }
                }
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
                if matches!(action, Some(Action::Create)) {
                    if let Some(id) = self.pending_attachment_session.take().filter(|id| !self.sessions.iter().any(|session| &session.id == id)) {
                        if let Some(path) = ui::create::attachment_directory(&self.service.tmux.support_dir, &id) {
                            let _ = std::fs::remove_dir_all(path);
                        }
                    }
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
                    self.attachments.clear();
                    self.launcher_issues = ui::create::LauncherIssuePicker::default();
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
                self.terminals.retain(|id, _| {
                    self.live.contains(id) || self.exited_sessions.contains_key(id)
                });
                self.terminal_errors.retain(|id, _| self.live.contains(id));
                self.attach_terminals();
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
                let was_editing_project = s.project_identity.is_some();
                s.apply_update(update);
                if was_editing_project && s.project_identity.is_none() {
                    s.dismiss_overlay(tx);
                }
                if was_creating && !s.creating {
                    s.overlay_origin = None;
                    // Its anchor left with the sheet.
                    if s.popup_menu.take().is_some() {
                        tx.resolve_popup_menu(None);
                    }
                    if s.selected_terminal().is_some() {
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
    changed |= s.launcher_issues.poll();
    if s.creating && !s.fixture {
        s.models.request(s.draft.agent, s.settings.values.open_code_subscription);
    }
    if s.models.poll() {
        changed = true;
    }
    if !s.terminals.is_empty() {
        for (id, terminal) in &mut s.terminals {
            changed |= terminal.poll::<AppState>(tx);
            if terminal.disconnected() && !s.terminal_errors.contains_key(id) {
                s.terminal_errors.insert(
                    id.clone(),
                    terminal
                        .error()
                        .unwrap_or("Terminal disconnected")
                        .to_owned(),
                );
                changed = true;
            }
        }
        tx.wake_after(Duration::from_millis(33));
    }
    changed |= ui::home::poll(s);
    changed |= ui::screenshots::poll(s);
    changed |= ui::project_identity::poll(s);
    changed |= ui::inspector::poll(s);
    changed |= ui::inspector_branches::poll(s);
    changed |= ui::inspector_log::poll(s);
    changed |= ui::inspector_checks::poll(s);
    changed |= ui::project_git::poll(s);
    changed |= ui::project_files::poll(s, tx);
    changed |= ui::review::poll(s);
    changed |= ui::project_issues::poll(s);
    changed |= ui::share::poll(s);
    changed |= ui::project_knowledge::poll(s);
    changed |= ui::monaco::poll(s, tx);
    changed |= ui::onboarding::poll(s, tx);
    changed |= ui::companion::poll(s, tx);
    if let Some(rx) = &s.stats_rx {
        match rx.try_recv() {
            Ok(stats) => {
                changed |= s.diff_stats != stats;
                if let Some(host) = s.service.companion.as_ref().filter(|_| s.diff_stats != stats) {
                    host.update(|world| world.diffs = stats.clone());
                }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shortcut {
    Home,
    AllSessions,
    Layout(ui::shell::Presentation),
    Tool(ui::shell::ProjectTool),
    StepSession(isize),
    Back,
    Forward,
    Restart,
    Delete,
}

/// The Mac `WorkspaceMenuCommands` keymap. `mod` is ⌘ on macOS and Ctrl elsewhere; off macOS
/// ⌃⌘ becomes Ctrl+Shift, ⇧⌘K stays the palette so Skills is Ctrl+Shift+S, and ⌥⌘[ ]
/// (AltGr types brackets on many layouts) becomes Ctrl+PageUp/PageDown, as in terminal tabs.
fn shortcut(ev: &KeyEvent, platform: rune::KeyPlatform) -> Option<Shortcut> {
    use rune::{KeyPlatform::{Linux, Windows}, Keybind};
    use ui::shell::{Presentation, ProjectTool};
    use Shortcut::*;
    static MAP: std::sync::LazyLock<Vec<(Keybind, Shortcut)>> = std::sync::LazyLock::new(|| {
        let off_mac = |mac: &str, other: &str| Keybind::new(mac).on(Linux, other).on(Windows, other);
        vec![
            (Keybind::new("mod+1"), Home),
            (Keybind::new("mod+2"), AllSessions),
            (off_mac("ctrl+mod+1", "ctrl+shift+1"), Layout(Presentation::Focus)),
            (off_mac("ctrl+mod+3", "ctrl+shift+3"), Layout(Presentation::Board)),
            (Keybind::new("mod+shift+u"), Tool(ProjectTool::Issues)),
            (Keybind::new("mod+shift+f"), Tool(ProjectTool::Files)),
            (off_mac("mod+shift+k", "ctrl+shift+s"), Tool(ProjectTool::Skills)),
            (Keybind::new("mod+shift+i"), Tool(ProjectTool::Rules)),
            (off_mac("alt+mod+[", "ctrl+pageup"), StepSession(-1)),
            (off_mac("alt+mod+]", "ctrl+pagedown"), StepSession(1)),
            (Keybind::new("mod+["), Back),
            (Keybind::new("mod+]"), Forward),
            (Keybind::new("mod+r"), Restart),
            (Keybind::new("mod+backspace"), Delete),
        ]
    });
    MAP.iter().find(|(bind, _)| bind.matches_on(ev, platform)).map(|(_, shortcut)| *shortcut)
}

/// Off macOS the primary modifier is Ctrl, which a shell needs (Ctrl+W, Ctrl+R, Ctrl+[):
/// while a terminal has focus, Ctrl+key without Shift goes to it, not to the app.
fn terminal_owns(ev: &KeyEvent, focused: Option<&str>, platform: rune::KeyPlatform) -> bool {
    platform != rune::KeyPlatform::Mac
        && focused.is_some_and(|key| key == "session-terminal" || key.starts_with("grid-terminal-"))
        && (ev.mods.ctrl || ev.mods.cmd)
        && !ev.mods.shift
        && match &ev.key {
            // Shells ignore Ctrl+digit and Ctrl+, so Home, All Sessions and Settings stay reachable.
            Key::Command(c) => !c.is_ascii_digit() && *c != ',',
            Key::Text(_) | Key::Backspace => true,
            _ => false,
        }
}

fn run_shortcut(s: &mut AppState, shortcut: Shortcut, tx: &mut Tx) -> bool {
    match shortcut {
        Shortcut::Home => s.navigate(Destination::Home),
        Shortcut::AllSessions => {
            s.navigate(Destination::AllSessions);
            s.set_presentation(ui::shell::Presentation::Focus);
        }
        Shortcut::Layout(presentation) => {
            s.navigate(Destination::AllSessions);
            s.set_presentation(presentation);
        }
        Shortcut::Tool(tool) => {
            let Some(project) = s.active_project().cloned() else { return false };
            s.navigate(Destination::ProjectTool(project.id, tool));
        }
        Shortcut::StepSession(offset) => {
            // Mac `step(by:)`: by recency, wrapping; with nothing selected, the most recent.
            let mut sorted: Vec<_> = s.sessions.iter().collect();
            sorted.sort_by_key(|session| std::cmp::Reverse(session.last_active_at_unix_ms));
            let Some(first) = sorted.first() else { return false };
            let target = s
                .selected
                .as_ref()
                .and_then(|id| sorted.iter().position(|session| &session.id == id))
                .map_or(first.id.clone(), |index| {
                    let count = sorted.len() as isize;
                    sorted[(index as isize + offset).rem_euclid(count) as usize].id.clone()
                });
            s.select(target);
        }
        Shortcut::Back | Shortcut::Forward => return s.travel(shortcut == Shortcut::Forward),
        Shortcut::Restart => {
            let Some(id) = s.selected.clone().filter(|_| s.ready && !s.fixture && !s.busy) else {
                return false;
            };
            s.request(Request::Restart { id, fresh: false });
        }
        Shortcut::Delete => {
            // A text field keeps its own delete-word / delete-line chord.
            let Some(id) = s.selected.clone().filter(|_| !tx.text_focused()) else { return false };
            s.open_confirmation(Confirmation::delete(s, id), tx);
        }
    }
    true
}

/// Linux has no native pop-up menus: Rune hands them here and `ui::popup_menu` draws them.
fn open_popup_menu(s: &mut AppState, req: rune::PopupMenuRequest, tx: &mut Tx) {
    // Keyboard focus starts on the checked item, as on the Mac.
    let item = req.positioned().or_else(|| {
        req.menu().entries().iter().find_map(|entry| match entry {
            rune::PopupEntry::Item(item) => Some(item.id()),
            _ => None,
        })
    });
    if let Some(id) = item {
        tx.focus(format!("popup-menu-item-{id}"), false);
    }
    s.popup_menu = Some(req);
}

fn on_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if let Some(host) = &s.service.companion {
        host.note_input();
    }
    if s.companion.sheet {
        if matches!(ev.key, Key::Escape) {
            ui::companion::close_sheet(s, tx);
            return true;
        }
        return false;
    }
    // An open menu owns the keyboard: Esc closes only it, arrows and Return go to its items.
    if s.popup_menu.is_some() {
        if matches!(ev.key, Key::Escape) {
            s.popup_menu = None;
            tx.resolve_popup_menu(None);
            return true;
        }
        return false;
    }
    // The sheet owns the keyboard: Esc skips, Enter is the primary button (Mac default action).
    if s.onboarding.is_open() {
        return ui::onboarding::key(s, ev, tx);
    }
    if s.session_actions.is_some() && matches!(ev.key, Key::Escape) {
        s.dismiss_overlay(tx);
        return true;
    }
    if terminal_owns(ev, tx.focused(), rune::KeyPlatform::current()) {
        return false;
    }
    if s.settings.open || s.review.open || s.handoff.is_some() || s.project_identity.is_some() || s.screenshots.preview_open() {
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
    if ui::home::handle_widget_key(s, ev) {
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
    } else if s.board.context_menu.is_some() && matches!(ev.key, Key::Escape) {
        s.board.context_menu = None;
        true
    } else if is_palette_shortcut(ev) {
        s.open_palette(tx);
        true
    } else if let Some(shortcut) = shortcut(ev, rune::KeyPlatform::current()) {
        run_shortcut(s, shortcut, tx)
    } else if ev.is_command('n') && (!ev.mods.shift || !cfg!(target_os = "macos")) {
        s.open_create(tx);
        true
    } else if ev.is_command('g') && ev.mods.shift {
        if let Some(project) = s.active_project().cloned() {
            s.navigate(Destination::ProjectTool(
                project.id,
                ui::shell::ProjectTool::Git,
            ));
            true
        } else {
            false
        }
    } else if ev.is_command('r') && ev.mods.shift {
        if let Some(id) = s.selected.clone().filter(|id| ui::review::can_open(s, id)) {
            ui::review::open(s, &id, tx);
            true
        } else {
            false
        }
    } else if ev.mods.alt && !ev.mods.primary() && !ev.mods.ctrl && !ev.mods.logo && !ev.mods.shift
    {
        let moved = match ev.key {
            Key::Left => s.travel(false),
            Key::Right => s.travel(true),
            _ => false,
        };
        if moved && s.selected_terminal().is_some() {
            tx.focus("session-terminal", true);
        }
        moved
    } else if ui::grid::handle_key(s, ev, tx) {
        true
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

    fn key(c: char, f: impl FnOnce(&mut rune::edit::Mods)) -> KeyEvent {
        let mut ev = KeyEvent::from(Key::Command(c));
        f(&mut ev.mods);
        ev
    }

    #[test]
    fn the_companion_pane_turns_the_link_on_and_escape_ends_pairing() {
        let (state, _) = test_state();
        let mut rt = rune::Runtime::new(state, ui::view, (1280.0, 820.0), rune::Env::new(true, 1.0));
        let press = |rt: &mut rune::Runtime<AppState>, key: &str| {
            rt.update(|s, tx| {
                ui::companion::poll(s, tx);
            });
            let _ = rt.frame(0.0);
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is visible"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            let _ = rt.frame(0.0);
        };
        rt.update(|s, _| s.settings.show());
        press(&mut rt, "settings.sidebar.companion");
        press(&mut rt, "CompanionSettings.Enabled");
        let host = rt.state.service.companion.clone().unwrap();
        assert!(host.is_enabled());
        press(&mut rt, "CompanionSettings.Pair");
        assert!(host.view().pairing.is_some());
        assert!(rt.find("companion-qr").is_some());
        rt.update(|s, tx| assert!(on_key(s, &KeyEvent::from(Key::Escape), tx)));
        assert!(host.view().pairing.is_none(), "a closed sheet must not leave its code valid");
        assert!(rt.state.settings.open, "Escape closes only the sheet");
        press(&mut rt, "CompanionSettings.Enabled");
        assert!(!host.is_enabled());
    }

    #[test]
    fn mac_menu_shortcuts_map_to_commands() {
        use rune::KeyPlatform::Mac;
        use ui::shell::{Presentation, ProjectTool};
        assert_eq!(shortcut(&key('1', |m| m.cmd = true), Mac), Some(Shortcut::Home));
        assert_eq!(shortcut(&key('2', |m| m.cmd = true), Mac), Some(Shortcut::AllSessions));
        assert_eq!(
            shortcut(&key('3', |m| (m.logo, m.ctrl) = (true, true)), Mac),
            Some(Shortcut::Layout(Presentation::Board))
        );
        assert_eq!(
            shortcut(&key('k', |m| (m.cmd, m.shift) = (true, true)), Mac),
            Some(Shortcut::Tool(ProjectTool::Skills))
        );
        assert_eq!(shortcut(&key('[', |m| (m.cmd, m.alt) = (true, true)), Mac), Some(Shortcut::StepSession(-1)));
        assert_eq!(shortcut(&key(']', |m| m.cmd = true), Mac), Some(Shortcut::Forward));
        assert_eq!(shortcut(&key('r', |m| m.cmd = true), Mac), Some(Shortcut::Restart));
        assert_eq!(shortcut(&key('r', |m| (m.cmd, m.shift) = (true, true)), Mac), None, "⇧⌘R is Review");
        let mut delete = KeyEvent::from(Key::Backspace);
        delete.mods.cmd = true;
        assert_eq!(shortcut(&delete, Mac), Some(Shortcut::Delete));
    }

    #[test]
    fn linux_shortcuts_avoid_the_palette_and_terminal_chords() {
        use rune::KeyPlatform::Linux;
        use ui::shell::{Presentation, ProjectTool};
        assert_eq!(
            shortcut(&key('1', |m| (m.ctrl, m.shift) = (true, true)), Linux),
            Some(Shortcut::Layout(Presentation::Focus))
        );
        assert_eq!(
            shortcut(&key('s', |m| (m.ctrl, m.shift) = (true, true)), Linux),
            Some(Shortcut::Tool(ProjectTool::Skills))
        );
        assert_eq!(shortcut(&key('k', |m| (m.ctrl, m.shift) = (true, true)), Linux), None, "Ctrl+Shift+K is the palette");
        let mut page_down = KeyEvent::from(Key::PageDown);
        page_down.mods.ctrl = true;
        assert_eq!(shortcut(&page_down, Linux), Some(Shortcut::StepSession(1)));

        let terminal = Some("session-terminal");
        assert!(terminal_owns(&key('r', |m| m.ctrl = true), terminal, Linux), "Ctrl+R is reverse search");
        assert!(terminal_owns(&key('w', |m| m.ctrl = true), Some("grid-terminal-a"), Linux));
        assert!(!terminal_owns(&key('1', |m| m.ctrl = true), terminal, Linux));
        assert!(!terminal_owns(&key('f', |m| (m.ctrl, m.shift) = (true, true)), terminal, Linux));
        assert!(!terminal_owns(&key('r', |m| m.ctrl = true), Some("sidebar"), Linux));
        assert!(!terminal_owns(&key('r', |m| m.cmd = true), terminal, rune::KeyPlatform::Mac));
    }

    #[test]
    fn file_menu_copies_the_absolute_path_to_the_clipboard() {
        let (mut state, root) = test_state();
        let root = root.to_str().unwrap();
        ui::project_files::enter(&mut state, root);
        state.confirmation = Some(Confirmation::ProjectFile {
            root: root.into(),
            operation: ui::project_files::FileOperation::Menu {
                path: "notes/Release plan.md".into(),
                directory: false,
            },
        });
        let mut runtime = rune::Runtime::new(state, ui::view, (1280.0, 820.0), rune::Env::new(true, 1.0));
        let clipboard = rune::clipboard::memory();
        runtime.use_clipboard(&clipboard);
        runtime.frame(0.0);
        let (x, y) = runtime.find("project-file-copy-path").expect("Copy Path is visible");
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(0.0);
        assert_eq!(&*clipboard.text().expect("Clipboard was written"), &format!("{root}/notes/Release plan.md"));
    }

    #[test]
    fn dragging_the_navigator_edge_resizes_it_within_bounds() {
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
        let drag = |rt: &mut rune::Runtime<AppState>, dx: f32| {
            let (x, y) = rt.find("navigator-divider").expect("divider is visible");
            rt.pointer_down(x, y);
            rt.pointer_move(x + dx, y);
            rt.pointer_up(x + dx, y);
            let _ = rt.frame(0.0);
        };
        drag(&mut rt, 100.0);
        assert_eq!(rt.state.navigator_width, 404.0);
        drag(&mut rt, 1000.0);
        assert_eq!(rt.state.navigator_width, 560.0);
        drag(&mut rt, -1000.0);
        assert_eq!(rt.state.navigator_width, 260.0);

        // Outside the read-only fixture, the width survives a restart.
        let (state, dir) = test_state();
        let mut rt =
            rune::Runtime::new(state, ui::view, (1280.0, 820.0), rune::Env::new(true, 1.0));
        let _ = rt.frame(0.0);
        drag(&mut rt, 50.0);
        assert_eq!(ui::sidebar::load_width(&dir), Some(354.0));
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
            share: None,
            shared_from: None,
            share_prompt_dismissed_pr: None,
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
    fn workspace_picker_opens_a_menu_with_the_current_choice_checked() {
        let (mut state, dir) = test_state();
        let project = CoreProjectRecord {
            is_collaborative: false,
            id: "p1".into(),
            name: "Flotilla".into(),
            root_path: dir.to_string_lossy().into_owned(),
            icon: None,
            accent_color: None,
        };
        state.select_draft_project(Some(&project));
        state.directory = TextEdit::new(&project.root_path);
        state.projects = vec![project];
        state.creating = true;
        let mut rt = rune::App::new(AppSpec::new("Flotilla", (1280.0, 820.0), AppState::default, ui::view))
            .init(move || state)
            .on_key_capture(on_key)
            .on_popup_menu(open_popup_menu)
            .headless_runtime((1280.0, 820.0), rune::Env::new(true, 1.0));
        let press = |rt: &mut rune::Runtime<AppState>, key: &str| {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is visible"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            let _ = rt.frame(0.0);
        };
        // macOS and Windows show a native menu; Linux hands it to `open_popup_menu`.
        let native = rune::popup_menu_supported();
        let items = |rt: &rune::Runtime<AppState>| -> Option<Vec<(String, bool)>> {
            let menu = if native { rt.popup_menu() } else { rt.state.popup_menu.as_ref().map(|req| req.menu()) };
            Some(
                menu?
                    .entries()
                    .iter()
                    .filter_map(|entry| match entry {
                        rune::PopupEntry::Item(item) => Some((item.title().to_owned(), item.is_checked())),
                        _ => None,
                    })
                    .collect(),
            )
        };
        let _ = rt.frame(0.0);

        press(&mut rt, "project-picker");
        assert_eq!(items(&rt), Some(vec![("General".into(), false), ("Flotilla".into(), true)]));
        if native {
            rt.resolve_popup(Some("0")).unwrap();
            let _ = rt.frame(0.0);
        } else {
            press(&mut rt, "popup-menu-item-0");
        }
        assert_eq!(items(&rt), None);
        assert_eq!(rt.state.draft.project_id, None, "General was picked");

        if !native {
            // Esc closes only the menu, not the sheet under it.
            press(&mut rt, "project-picker");
            assert!(rt.state.popup_menu.is_some());
            rt.key(KeyEvent::from(Key::Escape));
            let _ = rt.frame(0.0);
            assert!(rt.state.popup_menu.is_none());
            assert!(rt.state.creating);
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
            tx.focus("session-handoff-menu", true);
        });
        let _ = rt.frame(0.0);
        rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
        assert_eq!(focused.as_deref(), Some("session-handoff-menu"));
        rt.update(|s, tx| handled = on_key(s, &esc, tx));
        assert!(handled);
        assert!(rt.state.handoff.is_none());
        let _ = rt.frame(0.0);
        rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
        assert_eq!(focused.as_deref(), Some("session-handoff"));
    }

    #[test]
    fn project_git_and_review_flows() {
        let fleet = flotilla_core::present::fixture::load(
            fixture_bytes("mixed-statuses").expect("mixed-statuses fixture"),
        )
        .expect("parse fixture");
        let project_id = fleet.projects[0].id.clone();
        let working_id = fleet
            .sessions
            .iter()
            .find(|s| s.status == Some(SessionStatus::Working))
            .expect("working session")
            .id
            .clone();
        let review_id = fleet
            .sessions
            .iter()
            .find(|s| s.status == Some(SessionStatus::ReadyForReview))
            .expect("readyForReview session")
            .id
            .clone();

        let mut state = AppState::with_service(SessionService::fixture(fleet));
        state.fixture = true;
        while let Ok(update) = state.service.updates.try_recv() {
            state.apply_update(update);
        }
        let mut rt =
            rune::Runtime::new(state, ui::view, (1280.0, 820.0), rune::Env::new(true, 1.0));
        let _ = rt.frame(0.0);

        // Project Git opens on Commits by default and switches to Changes via GitContext.
        rt.update(|s, _| {
            s.navigate(Destination::ProjectTool(
                project_id.clone(),
                ui::shell::ProjectTool::Git,
            ));
        });
        assert_eq!(
            rt.state.project_git.get(&project_id).map(|g| g.subtab),
            Some(ui::project_git::SubTab::Commits)
        );
        rt.update(|s, _| {
            s.navigate(Destination::ProjectGitContext(
                project_id.clone(),
                ui::project_overview::GitContext {
                    changes: true,
                    worktree: Some("/tmp/wt-review".into()),
                    commit: None,
                },
            ));
        });
        let git_state = rt.state.project_git.get(&project_id).expect("project git");
        assert_eq!(git_state.subtab, ui::project_git::SubTab::Changes);
        assert_eq!(git_state.scope_path, "/tmp/wt-review");

        // Review cannot open on Working, opens on ReadyForReview, compiles comments, and closes on Escape.
        rt.update(|s, tx| {
            assert!(!ui::review::can_open(s, &working_id));
            ui::review::open(s, &working_id, tx);
            assert!(!s.review.open);
            assert!(ui::review::can_open(s, &review_id));
            tx.focus("session-review", true);
            ui::review::open(s, &review_id, tx);
            assert!(s.review.open);
            s.review.comments.push(ui::review::ReviewComment {
                path: "src/lib.rs".into(),
                side: None,
                line: Some(12),
                body: "Handle empty input".into(),
            });
            s.review.comment_draft = Some((
                "src/lib.rs".into(),
                Some(ui::inspector::DiffSide::New),
                Some(14),
                TextEdit::new("Draft comment"),
            ));
            s.dismiss_overlay(tx);
            assert!(!s.review.open);
            ui::review::open(s, &review_id, tx);
            assert!(s.review.open);
            assert_eq!(
                s.review.comment_draft.as_ref().map(|d| d.3.text.as_str()),
                Some("Draft comment")
            );
        });
        let prompt = rt.state.review.compile_prompt();
        assert!(prompt.contains("src/lib.rs"));
        assert!(prompt.contains("line 12"));
        assert!(prompt.contains("Handle empty input"));

        let esc = KeyEvent::from(Key::Escape);
        let mut handled = false;
        rt.update(|s, tx| handled = on_key(s, &esc, tx));
        assert!(handled);
        assert!(!rt.state.review.open);
    }
}
fn on_ime(s: &mut AppState, ime: &Ime, tx: &mut Tx) -> bool {
    if ui::monaco::ime(s, ime, tx) {
        return true;
    }
    if s.settings.open || s.handoff.is_some() {
        return false;
    }
    let Some(terminal) = s.focused_terminal_mut(tx.focused()) else {
        return false;
    };
    match ime {
        Ime::Commit(text) => {
            terminal.commit_ime(text);
            true
        }
        Ime::Preedit(text, ..) => {
            terminal.set_preedit(text);
            true
        }
        Ime::Enabled | Ime::Disabled => {
            terminal.set_preedit("");
            true
        }
        _ => false,
    }
}

fn main() {
    let mut args: Vec<_> = std::env::args().skip(1).collect();
    let fixture_appearance = if let Some(position) = args.iter().position(|arg| arg == "--appearance") {
        if position + 1 == args.len() {
            eprintln!("--appearance requires light or dark");
            std::process::exit(2);
        }
        let value = args.remove(position + 1);
        args.remove(position);
        match value.as_str() {
            "light" => Some(flotilla_core::settings::CoreAppearanceMode::Light),
            "dark" => Some(flotilla_core::settings::CoreAppearanceMode::Dark),
            _ => {
                eprintln!("Unknown --appearance: {value} (expected light or dark)");
                std::process::exit(2);
            }
        }
    } else {
        None
    };
    let fixture = if let Some(position) = args.iter().position(|arg| arg == "--fixture") {
        if position + 1 == args.len() {
            eprintln!("--fixture requires a fleet name");
            std::process::exit(2);
        }
        let name = args.remove(position + 1);
        args.remove(position);
        let ci = flotilla_core::ci::Fixture::named(&name);
        let fixture_name = if ci.is_some() {
            "mixed-statuses"
        } else {
            &name
        };
        match fixture_bytes(fixture_name)
            .ok_or_else(|| format!("Unknown fleet fixture: {name}"))
            .and_then(flotilla_core::present::fixture::load)
        {
            Ok(mut fleet) => {
                if ci.is_some() {
                    let id = fleet
                        .sessions
                        .iter()
                        .find(|session| {
                            session.worktree.is_some()
                                && session.status
                                    == Some(flotilla_core::domain::SessionStatus::ReadyForReview)
                        })
                        .expect("mixed-statuses has a worktree session ready for review")
                        .id
                        .clone();
                    fleet.sessions.retain(|session| session.id == id);
                }
                Some((fleet, ci))
            }
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(2);
            }
        }
    } else {
        None
    };
    // Matches flotilla-rune.desktop, so docks group the window with its launcher and icon.
    rune::set_app_id("flotilla-rune");
    rune::set_app_icon(include_bytes!("../assets/icon/512.png").as_slice()).ok();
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
        Some((fleet, ci)) => {
            let mut state = AppState::with_service(SessionService::fixture(fleet));
            state.fixture = true;
            state.fixture_appearance = fixture_appearance.clone();
            state.checks.fixture = ci;
            state
        }
        None => AppState::default(),
    })
    .args(args)
    .on_key_capture(on_key)
    .on_popup_menu(open_popup_menu)
    .on_focus(|s, focused, _| {
        s.window_active = focused;
        if let Some(host) = &s.service.companion {
            host.set_active(focused);
        }
    })
    .on_ime(on_ime)
    .run();
}
