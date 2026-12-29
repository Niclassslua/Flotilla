//! Session sharing on Linux, over the core's `ShareService`: the Share sheet,
//! the import list with Take Over, and a read-only transcript viewer. Same
//! sections and rules as the Mac (`Flotilla/Features/Sharing/`); the format,
//! redaction and git live in the core. See `docs/session-sharing.md`.

use super::project_issues::{background, receive};
use super::*;
use flotilla_core::{
    share::service::{
        normalized_share_remote, share_pull_request_to_offer, ShareDraft, ShareListing, SharePublished,
        ShareService, ShareTakeOver,
    },
    transcript::CanonicalEntry,
};
use rune::Tx;
use std::{collections::HashSet, sync::mpsc::Receiver, sync::Arc, time::SystemTime};

type Task<T> = Option<Receiver<Result<T, String>>>;

#[derive(Default)]
pub(crate) struct Sharing {
    service: Option<Arc<ShareService>>,
    sheet: Option<Sheet>,
    /// The session being unshared, and the push that removes its ref.
    unsharing: Option<String>,
    unshare_task: Task<()>,
    /// A taken-over session to open once the fleet update brings it in.
    opening: Option<String>,
}

enum Sheet {
    Share(ShareSheet),
    Import(ImportSheet),
    View(Viewer),
}

struct ShareSheet {
    session_id: String,
    draft: Option<Result<ShareDraft, String>>,
    preparing: Task<ShareDraft>,
    link: Option<i64>,
    reviewing: bool,
    publishing: Task<SharePublished>,
    /// After publishing: the comment warning, if any.
    done: Option<Option<String>>,
}

struct ImportSheet {
    project_id: Option<String>,
    remote: TextEdit,
    listings: Option<Result<Vec<ShareListing>, String>>,
    loading: Task<Vec<ShareListing>>,
    take_over: Option<TakeOverForm>,
}

struct TakeOverForm {
    listing: ShareListing,
    agent: AgentKind,
    branch: TextEdit,
    naming: Task<String>,
    running: Task<ShareTakeOver>,
    error: Option<String>,
}

struct Viewer {
    listing: ShareListing,
    project_id: Option<String>,
    entries: Option<Result<Vec<CanonicalEntry>, String>>,
    loading: Task<Vec<CanonicalEntry>>,
    query: TextEdit,
    expanded: HashSet<usize>,
}

impl Sharing {
    fn service(&mut self) -> Arc<ShareService> {
        self.service.get_or_insert_with(crate::api::share_service).clone()
    }

    pub(crate) fn is_open(&self) -> bool {
        self.sheet.is_some()
    }

    pub(crate) fn close(&mut self) {
        let busy = match &self.sheet {
            Some(Sheet::Share(sheet)) => sheet.publishing.is_some(),
            Some(Sheet::Import(sheet)) => sheet.take_over.as_ref().is_some_and(|f| f.running.is_some()),
            _ => false,
        };
        if !busy {
            self.sheet = None;
        }
    }
}

// MARK: - Entry points

pub(crate) fn unavailable_reason(s: &AppState, session: &CoreSessionRecord) -> Option<String> {
    if s.fixture {
        return Some("Sharing is unavailable in fixture mode.".into());
    }
    flotilla_core::share::service::unavailable_reason(session)
}

pub(crate) fn open_share(s: &mut AppState, id: &str, tx: &mut Tx) {
    let Some(session) = s.sessions.iter().find(|row| row.id == id).cloned() else { return };
    let service = s.sharing.service();
    s.remember_overlay_focus(tx);
    s.sharing.sheet = Some(Sheet::Share(ShareSheet {
        session_id: id.into(),
        draft: None,
        preparing: Some(background(move || service.prepare(session).map_err(|e| e.to_string()))),
        link: None,
        reviewing: false,
        publishing: None,
        done: None,
    }));
    tx.focus("share-sheet", true);
}

/// `project_id: None` opens by repository URL or `owner/repo`.
pub(crate) fn open_import(s: &mut AppState, project_id: Option<String>, tx: &mut Tx) {
    s.remember_overlay_focus(tx);
    let mut sheet = ImportSheet { project_id, remote: TextEdit::new(""), listings: None, loading: None, take_over: None };
    if sheet.project_id.is_some() {
        load(s, &mut sheet);
    }
    s.sharing.sheet = Some(Sheet::Import(sheet));
    tx.focus("shared-sessions", true);
}

pub(crate) fn unshare(s: &mut AppState, id: &str) {
    let Some(session) = s.sessions.iter().find(|row| row.id == id).cloned() else { return };
    let service = s.sharing.service();
    s.message = Some("Removing the share…".into());
    s.sharing.unsharing = Some(id.into());
    s.sharing.unshare_task = Some(background(move || service.unshare(session).map_err(|e| e.to_string())));
}

fn load(s: &mut AppState, sheet: &mut ImportSheet) {
    let service = s.sharing.service();
    let root = sheet.project_id.as_ref().and_then(|id| s.projects.iter().find(|p| &p.id == id)).map(|p| p.root_path.clone());
    let remote = normalized_share_remote(sheet.remote.text.clone());
    sheet.listings = None;
    sheet.loading = Some(background(move || match root {
        Some(root) => service.list_in_project(root),
        None => service.list_at_remote(remote),
    }
    .map_err(|e| e.to_string())));
}

// MARK: - Polling

pub(crate) fn poll(s: &mut AppState) -> bool {
    let mut changed = false;
    if let Some(result) = receive(&mut s.sharing.unshare_task) {
        let id = s.sharing.unsharing.take().unwrap_or_default();
        match result {
            Ok(()) => {
                s.message = Some("Share removed from the remote.".into());
                s.request(Request::SaveShare { id, share: None, dismissed_pr: None });
            }
            Err(error) => s.message = Some(format!("Couldn't unshare: {error}")),
        }
        changed = true;
    }
    let mut requests = Vec::new();
    let mut open = None;
    match &mut s.sharing.sheet {
        Some(Sheet::Share(sheet)) => {
            if let Some(result) = receive(&mut sheet.preparing) {
                sheet.link = result.as_ref().ok().and_then(|d| d.pull_request);
                sheet.draft = Some(result);
                changed = true;
            }
            if let Some(result) = receive(&mut sheet.publishing) {
                match result {
                    Ok(published) => {
                        // "Don't link" also answers the prompt for the offered PR.
                        let offered = sheet.draft.as_ref().and_then(|d| d.as_ref().ok()).and_then(|d| d.pull_request);
                        requests.push(Request::SaveShare {
                            id: sheet.session_id.clone(),
                            share: Some(published.share),
                            dismissed_pr: if sheet.link.is_none() { offered } else { None },
                        });
                        sheet.done = Some(published.comment_error.map(|e| format!("Shared, but the pull request comment failed: {e}")));
                    }
                    Err(error) => sheet.draft = Some(Err(error)),
                }
                changed = true;
            }
        }
        Some(Sheet::Import(sheet)) => {
            if let Some(result) = receive(&mut sheet.loading) {
                sheet.listings = Some(result);
                changed = true;
            }
            if let Some(form) = &mut sheet.take_over {
                if let Some(Ok(branch)) = receive(&mut form.naming) {
                    form.branch = TextEdit::new(branch);
                    changed = true;
                }
                if let Some(result) = receive(&mut form.running) {
                    match result {
                        Ok(taken) => {
                            let manifest = form.listing.manifest.clone().expect("take-over needs a manifest");
                            let session = session_for(&taken, &manifest, sheet.project_id.clone());
                            open = Some(session.id.clone());
                            requests.push(Request::StartShared(session));
                            s.sharing.sheet = None;
                        }
                        Err(error) => form.error = Some(error),
                    }
                    changed = true;
                }
            }
        }
        Some(Sheet::View(viewer)) => {
            if let Some(result) = receive(&mut viewer.loading) {
                viewer.entries = Some(result);
                changed = true;
            }
        }
        None => {}
    }
    for request in requests {
        s.request(request);
    }
    s.sharing.opening = open.or(s.sharing.opening.take());
    if let Some(id) = s.sharing.opening.take() {
        if s.sessions.iter().any(|row| row.id == id) {
            s.select(id);
            changed = true;
        } else {
            s.sharing.opening = Some(id);
        }
    }
    changed
}

fn session_for(taken: &ShareTakeOver, manifest: &flotilla_core::share::package::ShareManifest, project_id: Option<String>) -> CoreSessionRecord {
    let now = flotilla_core::session::lifecycle::now_unix_ms();
    let session = &manifest.session;
    CoreSessionRecord {
        id: uuid::Uuid::new_v4().to_string(),
        title: session.title.clone(),
        goal: session.goal.clone(),
        agent: taken.agent,
        model: None,
        effort: None,
        project_id,
        working_directory: taken.worktree.worktree_path.clone(),
        worktree: Some(taken.worktree.clone()),
        status: None,
        waiting_reason: None,
        status_changed_at_unix_ms: None,
        kanban_column_id: None,
        workflow_stage: None,
        starting_mode: flotilla_core::domain::SessionMode::Act,
        agent_session_id: Some(taken.handle.native_session_id.clone()),
        native_transcript_path: taken.handle.transcript_path.clone(),
        pending_handoff: None,
        linked_issue: match (session.linked_issue_number, &session.linked_issue_title, &session.linked_issue_url) {
            (Some(number), Some(title), Some(url)) => Some(flotilla_core::store::CoreIssueLinkRecord { number, title: title.clone(), url: url.clone() }),
            _ => None,
        },
        share: None,
        shared_from: Some(taken.origin.clone()),
        share_prompt_dismissed_pr: None,
        terminal_scrollback: Vec::new(),
        created_at_unix_ms: now,
        last_active_at_unix_ms: now,
        is_unreadable: false,
        unreadable_reason: None,
    }
}

// MARK: - Views

pub(super) fn view(s: &AppState) -> El {
    let panel = col()
        .w(620.0)
        .max_h(720.0)
        .padding(spacing::X_LARGE)
        .gap(spacing::MEDIUM)
        .fill(color(dark::surfaces::ELEVATED))
        .radius(radii::LARGE)
        .border(borders::THIN, color(dark::stroke::SUBTLE));
    match &s.sharing.sheet {
        Some(Sheet::Share(sheet)) => share_view(s, panel, sheet),
        Some(Sheet::Import(sheet)) => import_view(s, panel, sheet),
        Some(Sheet::View(viewer)) => viewer_view(s, panel.w(860.0).max_h(820.0), viewer),
        None => panel,
    }
}

fn title(value: &str) -> El {
    text(value).font(rune::TextStyle::new(18.0, 600.0).family(theme::BODY.family))
}

fn summary_row(s: &AppState, glyph: &str, label: &str, value: El) -> El {
    row()
        .w_full()
        .gap(spacing::SMALL)
        .child(icon(s, glyph, 14.0))
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(caption(label).color(color(dark::text::MUTED))).child(value))
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn footer(cancel_label: &str, primary: Option<El>) -> El {
    row()
        .w_full()
        .justify_end()
        .gap(spacing::SMALL)
        .child(button("share-cancel", cancel_label).on_press_tx(AppState::dismiss_overlay))
        .children(primary)
}

fn share_view(s: &AppState, panel: El, sheet: &ShareSheet) -> El {
    let session = s.sessions.iter().find(|row| row.id == sheet.session_id);
    let heading = if session.is_some_and(|row| row.share.is_some()) { "Update Share" } else { "Share Session" };
    let panel = panel.key("share-sheet").label(heading).role("dialog").focusable(true).child(title(heading));
    let draft = match &sheet.draft {
        None => return panel.child(caption("Reading the conversation and checking the repository…")).child(footer("Cancel", None)),
        Some(Err(error)) => return panel.child(caption(error.clone()).color(color(dark::status::CRASHED)).wrap()).child(footer("Close", None)),
        Some(Ok(draft)) => draft,
    };
    if let Some(warning) = &sheet.done {
        return done_view(s, panel, draft, sheet.link, warning.as_deref());
    }
    let user_turns = draft.entries.iter().filter(|e| matches!(e, CanonicalEntry::UserMessage { .. })).count();
    let mut body = col().w_full().gap(spacing::MEDIUM).scroll(rune::ScrollSpec::default()).max_h(480.0);
    let mut conversation = format!("{} · {}", plural(user_turns, "prompt", "prompts"), plural(draft.entries.len(), "entry", "entries"));
    if draft.sliced_at_compaction {
        conversation.push_str(" · from the last compaction");
    }
    body = body
        .child(summary_row(s, "message-square", "Conversation", text(conversation)))
        .child(summary_row(
            s,
            "git-branch",
            "Code",
            text(format!(
                "{} · {}",
                draft.head_branch,
                if draft.uncommitted_file_count == 0 {
                    "no uncommitted changes".to_string()
                } else {
                    format!("{} with uncommitted changes", plural(draft.uncommitted_file_count as usize, "file", "files"))
                }
            )),
        ));
    let secrets = if draft.hits.is_empty() {
        "None found".to_string()
    } else {
        format!("{} masked before sharing", plural(draft.hits.len(), "value", "values"))
    };
    let mut secrets_row = col().w_full().gap(spacing::X_SMALL).child(text(secrets));
    if !draft.hits.is_empty() {
        secrets_row = secrets_row.child(
            button("share-review-secrets", if sheet.reviewing { "Hide masked values" } else { "Review masked values" })
                .on_press(|s: &mut AppState| {
                    if let Some(Sheet::Share(sheet)) = &mut s.sharing.sheet {
                        sheet.reviewing = !sheet.reviewing;
                    }
                }),
        );
        if sheet.reviewing {
            for hit in &draft.hits {
                secrets_row = secrets_row.child(
                    row()
                        .gap(spacing::SMALL)
                        .child(caption(rule_name(&hit.rule)).color(color(dark::text::MUTED)).w(120.0))
                        .child(rune::text(hit.context.clone()).font(theme::MONO_CAPTION).color(color(dark::text::SECONDARY)).grow(1.0).min_w(0.0).wrap()),
                );
            }
        }
    }
    body = body.child(summary_row(s, "shield", "Secrets", secrets_row));
    let audience = match draft.visibility.as_deref() {
        Some("public") => format!("Anyone who can read {} — it's public", draft.repository),
        Some(_) => format!("People with access to {}", draft.repository),
        None => format!("People with access to {}", draft.repository),
    };
    body = body
        .child(summary_row(s, "users", "Who can open it", text(audience).wrap()))
        .child(summary_row(s, "tag", "Ref", rune::text(draft.ref_name.clone()).font(theme::MONO_CAPTION).color(color(dark::text::SECONDARY)).wrap()));

    let mut pr = col().w_full().gap(2.0);
    let choice = |key: String, label: String, value: Option<i64>, selected: bool| {
        button_content(key, &label)
            .checked(selected)
            .w_full()
            .px(spacing::SMALL)
            .py(4.0)
            .fill(if selected { color(dark::accent::OCEAN).alpha(0.22) } else { rune::Color::TRANSPARENT })
            .child(caption(label).color(color(if selected { dark::text::PRIMARY } else { dark::text::SECONDARY })).truncate())
            .on_press(move |s: &mut AppState| {
                if let Some(Sheet::Share(sheet)) = &mut s.sharing.sheet {
                    sheet.link = value;
                }
            })
    };
    for choice_pr in &draft.pull_request_choices {
        pr = pr.child(choice(
            format!("share-pr-{}", choice_pr.number),
            format!("#{} {}", choice_pr.number, choice_pr.title),
            Some(choice_pr.number),
            sheet.link == Some(choice_pr.number),
        ));
    }
    pr = pr.child(choice("share-pr-none".into(), "Don't link a pull request".into(), None, sheet.link.is_none()));
    body = body.child(summary_row(s, "git-pull-request", "Pull request comment (names the ref, nothing from the conversation)", pr));
    for warning in &draft.warnings {
        body = body.child(caption(warning.clone()).color(color(dark::status::WAITING)).wrap());
    }
    let publishing = sheet.publishing.is_some();
    let label = match (publishing, draft.session.share.is_some()) {
        (true, _) => "Sharing…",
        (false, true) => "Update Share",
        (false, false) => "Share",
    };
    let publish = button("share-publish", label).disabled(publishing).fill(color(dark::accent::OCEAN).alpha(0.35)).on_press(|s: &mut AppState| {
        let service = s.sharing.service();
        if let Some(Sheet::Share(sheet)) = &mut s.sharing.sheet {
            if let Some(Ok(draft)) = &sheet.draft {
                let (draft, link) = (draft.clone(), sheet.link);
                sheet.publishing = Some(background(move || service.publish(draft, link).map_err(|e| e.to_string())));
            }
        }
    });
    panel.child(body).child(footer("Cancel", Some(publish)))
}

fn done_view(s: &AppState, panel: El, draft: &ShareDraft, link: Option<i64>, warning: Option<&str>) -> El {
    let project = draft.session.project_id.as_ref().and_then(|id| s.projects.iter().find(|p| &p.id == id));
    let mut panel = panel
        .child(text(match link {
            Some(pr) => format!("Shared and linked on #{pr}."),
            None => "Shared.".into(),
        }))
        .child(caption("Teammates open it from Shared Sessions in their copy of this repository.").wrap())
        .children(warning.map(|w| caption(w.to_owned()).color(color(dark::status::WAITING)).wrap()));
    if let Some(project) = project {
        let (id, value) = (project.id.clone(), !project.is_collaborative);
        panel = panel.child(
            button_content("share-collaborative", "Collaborative project")
                .checked(project.is_collaborative)
                .child(icon(s, if project.is_collaborative { "check-square" } else { "square" }, 13.0))
                .child(caption("Collaborative project: offer to share when a pull request opens"))
                .on_press(move |s: &mut AppState| s.request(Request::SetCollaborative { project_id: id.clone(), value })),
        );
    }
    panel.child(footer("Done", None))
}

fn rule_name(rule: &str) -> String {
    match rule {
        "private-key" => "Private key",
        "aws-access-key" => "AWS key",
        "github-token" => "GitHub token",
        "anthropic-key" => "Anthropic key",
        "openai-key" => "OpenAI key",
        "slack-token" => "Slack token",
        "stripe-key" => "Stripe key",
        "google-api-key" => "Google API key",
        "jwt" => "JWT",
        "url-credentials" => "URL password",
        "env-assignment" => "Secret variable",
        "known-env-value" => "Your env value",
        other => other,
    }
    .into()
}

fn ago(unix_ms: i64) -> String {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    match (now - unix_ms).max(0) / 60_000 {
        0 => "just now".into(),
        m if m < 60 => format!("{m}m ago"),
        m if m < 60 * 24 => format!("{}h ago", m / 60),
        m => format!("{}d ago", m / (60 * 24)),
    }
}

fn import_view(s: &AppState, panel: El, sheet: &ImportSheet) -> El {
    let project = sheet.project_id.as_ref().and_then(|id| s.projects.iter().find(|p| &p.id == id));
    let mut panel = panel
        .key("shared-sessions")
        .label("Shared sessions")
        .role("dialog")
        .focusable(true)
        .child(title(&match project {
            Some(project) => format!("Shared Sessions · {}", project.name),
            None => "Open Shared Session".into(),
        }));
    if let Some(form) = &sheet.take_over {
        return take_over_view(s, panel, form);
    }
    if project.is_none() {
        panel = panel.child(
            row()
                .w_full()
                .gap(spacing::SMALL)
                .child(
                    field(&sheet.remote, "shared-sessions-remote", "owner/repo or repository URL")
                        .grow(1.0)
                        .single_line()
                        .on_edit(|s: &mut AppState| match &mut s.sharing.sheet {
                            Some(Sheet::Import(sheet)) => &mut sheet.remote,
                            _ => unreachable!("edited only while the import sheet is open"),
                        }),
                )
                .child(button("shared-sessions-load", "List Shares").disabled(sheet.loading.is_some()).on_press(|s: &mut AppState| {
                    if let Some(Sheet::Import(mut sheet)) = s.sharing.sheet.take() {
                        load(s, &mut sheet);
                        s.sharing.sheet = Some(Sheet::Import(sheet));
                    }
                })),
        );
    }
    let mut list = col().w_full().gap(spacing::X_SMALL).scroll(rune::ScrollSpec::default()).max_h(440.0);
    match (&sheet.listings, sheet.loading.is_some()) {
        (_, true) => list = list.child(caption("Fetching shares…")),
        (None, false) => {}
        (Some(Err(error)), _) => list = list.child(caption(error.clone()).color(color(dark::status::CRASHED)).wrap()),
        (Some(Ok(listings)), _) if listings.is_empty() => list = list.child(caption("Nobody has shared a session in this repository yet.")),
        (Some(Ok(listings)), _) => {
            for (index, listing) in listings.iter().enumerate() {
                list = list.child(listing_row(s, index, listing, project.is_some()));
            }
        }
    }
    panel.child(list).child(footer("Close", None))
}

fn listing_row(s: &AppState, index: usize, listing: &ShareListing, can_take_over: bool) -> El {
    let mut row_el = row()
        .key(format!("shared-session-{index}"))
        .w_full()
        .center_y()
        .gap(spacing::SMALL)
        .padding(spacing::SMALL)
        .radius(radii::SMALL)
        .fill(color(dark::surfaces::PANEL));
    let Some(manifest) = listing.manifest.as_ref().filter(|_| listing.can_open()) else {
        return row_el.opacity(0.55).child(
            col()
                .grow(1.0)
                .child(text(listing.share.remote_ref.clone()).truncate())
                .child(caption(listing.problem.clone().unwrap_or_default())),
        );
    };
    let code = if manifest.code.has_uncommitted_changes { "with uncommitted changes" } else { "committed only" };
    row_el = row_el
        .child(logo(s, manifest.session.agent, 18.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(manifest.session.title.clone()).truncate())
                .child(caption(format!(
                    "@{} · {} · {} · {} {}",
                    manifest.sender.github_login,
                    ago(manifest.shared_at_unix_ms),
                    plural(manifest.transcript.user_turns as usize, "prompt", "prompts"),
                    manifest.code.head_branch,
                    code
                )).truncate()),
        );
    let view_listing = listing.clone();
    row_el = row_el.child(button(format!("shared-session-view-{index}"), "View").on_press_tx(move |s: &mut AppState, tx| {
        open_viewer(s, view_listing.clone(), tx);
    }));
    if can_take_over {
        let listing = listing.clone();
        row_el = row_el.child(button(format!("shared-session-take-over-{index}"), "Take Over…").on_press(move |s: &mut AppState| {
            begin_take_over(s, listing.clone());
        }));
    }
    row_el
}

fn targets(s: &AppState) -> Vec<AgentKind> {
    let service = s.sharing.service.clone().unwrap_or_else(crate::api::share_service);
    service.take_over_targets().into_iter().filter(|a| s.agents.contains(a)).collect()
}

fn begin_take_over(s: &mut AppState, listing: ShareListing) {
    let Some(manifest) = listing.manifest.clone() else { return };
    let available = targets(s);
    let agent = if available.contains(&manifest.session.agent) { manifest.session.agent } else { available.first().copied().unwrap_or(AgentKind::ClaudeCode) };
    let service = s.sharing.service();
    let Some(Sheet::Import(sheet)) = &mut s.sharing.sheet else { return };
    let Some(root) = sheet.project_id.as_ref().and_then(|id| s.projects.iter().find(|p| &p.id == id)).map(|p| p.root_path.clone()) else { return };
    sheet.take_over = Some(TakeOverForm {
        listing,
        agent,
        branch: TextEdit::new(""),
        naming: Some(background(move || {
            let login = service.current_login(root.clone()).unwrap_or_else(|_| std::env::var("USER").unwrap_or_else(|_| "me".into()));
            Ok(service.default_branch_name(manifest, login, root))
        })),
        running: None,
        error: None,
    });
}

fn take_over_view(s: &AppState, panel: El, form: &TakeOverForm) -> El {
    let manifest = form.listing.manifest.as_ref().expect("take-over needs a manifest");
    let mut agents = row().w_full().gap(spacing::SMALL);
    for agent in targets(s) {
        let selected = agent == form.agent;
        agents = agents.child(
            button_content(format!("take-over-agent-{}", agent.case_name()), agent.display_name())
                .checked(selected)
                .padding(spacing::SMALL)
                .fill(if selected { color(dark::accent::OCEAN).alpha(0.22) } else { color(dark::surfaces::PANEL) })
                .child(logo(s, agent, 16.0))
                .child(caption(agent.display_name()))
                .on_press(move |s: &mut AppState| {
                    if let Some(Sheet::Import(ImportSheet { take_over: Some(form), .. })) = &mut s.sharing.sheet {
                        form.agent = agent;
                    }
                }),
        );
    }
    let running = form.running.is_some();
    let start = button("take-over-start", if running { "Taking Over…" } else { "Take Over" })
        .disabled(running || form.branch.text.trim().is_empty())
        .fill(color(dark::accent::OCEAN).alpha(0.35))
        .on_press(|s: &mut AppState| {
            let service = s.sharing.service();
            let base = s.settings.values.worktree_base_directory.clone();
            let Some(Sheet::Import(sheet)) = &mut s.sharing.sheet else { return };
            let Some(root) = sheet.project_id.as_ref().and_then(|id| s.projects.iter().find(|p| &p.id == id)).map(|p| p.root_path.clone()) else { return };
            let Some(form) = &mut sheet.take_over else { return };
            let (listing, agent, branch) = (form.listing.clone(), form.agent, form.branch.text.trim().to_owned());
            form.error = None;
            form.running = Some(background(move || service.take_over(listing, root, agent, branch, base).map_err(|e| e.to_string())));
        });
    panel
        .child(caption(format!(
            "A copy of @{}'s session: a new worktree on its own branch with their uncommitted changes, and the conversation continued in the agent you pick. Nothing syncs back.",
            manifest.sender.github_login
        )).wrap())
        .child(caption("Continue in").color(color(dark::text::MUTED)))
        .child(agents)
        .child(caption("Branch").color(color(dark::text::MUTED)))
        .child(field(&form.branch, "take-over-branch", "Branch name").single_line().on_edit(|s: &mut AppState| {
            match &mut s.sharing.sheet {
                Some(Sheet::Import(ImportSheet { take_over: Some(form), .. })) => &mut form.branch,
                _ => unreachable!("edited only while the take-over form is open"),
            }
        }))
        .children(form.error.clone().map(|e| caption(e).color(color(dark::status::CRASHED)).wrap()))
        .child(
            row()
                .w_full()
                .justify_end()
                .gap(spacing::SMALL)
                .child(button("take-over-back", "Back").disabled(running).on_press(|s: &mut AppState| {
                    if let Some(Sheet::Import(sheet)) = &mut s.sharing.sheet {
                        sheet.take_over = None;
                    }
                }))
                .child(start),
        )
}

fn open_viewer(s: &mut AppState, listing: ShareListing, tx: &mut Tx) {
    let service = s.sharing.service();
    let project_id = match &s.sharing.sheet {
        Some(Sheet::Import(sheet)) => sheet.project_id.clone(),
        _ => None,
    };
    let read = listing.clone();
    s.sharing.sheet = Some(Sheet::View(Viewer {
        listing,
        project_id,
        entries: None,
        loading: Some(background(move || service.load_transcript(read).map_err(|e| e.to_string()))),
        query: TextEdit::new(""),
        expanded: HashSet::new(),
    }));
    tx.focus("shared-viewer", true);
}

// MARK: - Viewer

/// One row of the read-only transcript: a message, or a run of tool calls.
enum Item<'a> {
    User(&'a str),
    Assistant(&'a str),
    Note(String),
    Tools(Vec<(&'a str, &'a [u8], Option<(&'a str, bool)>)>),
}

fn layout(entries: &[CanonicalEntry]) -> Vec<Item<'_>> {
    let results: HashMap<&str, (&str, bool)> = entries
        .iter()
        .filter_map(|e| match e {
            CanonicalEntry::ToolResult { tool_use_id, output, is_error, .. } => Some((tool_use_id.as_str(), (output.as_str(), *is_error))),
            _ => None,
        })
        .collect();
    let mut items: Vec<Item> = Vec::new();
    for entry in entries {
        match entry {
            CanonicalEntry::UserMessage { text, .. } => items.push(Item::User(text)),
            CanonicalEntry::AssistantMessage { text, .. } => items.push(Item::Assistant(text)),
            CanonicalEntry::SystemNote { text, .. } => items.push(Item::Note(text.clone())),
            CanonicalEntry::HandoffMarker { from, to, reason, .. } => {
                items.push(Item::Note(format!("Moved from {} to {} — {reason}", from.display_name(), to.display_name())))
            }
            CanonicalEntry::Image { filename, .. } => items.push(Item::Note(format!("Image{}", filename.as_ref().map(|f| format!(" {f}")).unwrap_or_default()))),
            CanonicalEntry::ToolUse { id, tool, input, .. } => {
                let call = (tool.as_str(), input.as_slice(), results.get(id.as_str()).copied());
                match items.last_mut() {
                    Some(Item::Tools(calls)) => calls.push(call),
                    _ => items.push(Item::Tools(vec![call])),
                }
            }
            CanonicalEntry::ToolResult { .. } => {}
        }
    }
    items
}

fn tool_summary(tool: &str, input: &[u8]) -> String {
    let value: serde_json::Value = serde_json::from_slice(input).unwrap_or_default();
    let detail = ["command", "file_path", "path", "pattern", "url", "description", "query"]
        .iter()
        .find_map(|key| value.get(key).and_then(|v| v.as_str().map(str::to_owned).or_else(|| v.as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" ")))))
        .unwrap_or_default();
    let detail = detail.lines().next().unwrap_or_default().replace("<worktree>/", "");
    if detail.is_empty() { tool.to_owned() } else { format!("{tool}  {detail}") }
}

/// `AskUserQuestion`: the questions, their options, and which were picked.
fn question_card(s: &AppState, input: &[u8], output: Option<&str>) -> Option<El> {
    let value: serde_json::Value = serde_json::from_slice(input).ok()?;
    let questions = value.get("questions")?.as_array()?;
    let answer = output.unwrap_or_default();
    let mut card = col().w_full().gap(spacing::SMALL).padding(spacing::SMALL).radius(radii::SMALL).fill(color(dark::surfaces::PANEL));
    for question in questions {
        let prompt = question.get("question").and_then(|q| q.as_str()).unwrap_or_default();
        card = card.child(text(prompt.to_owned()).wrap());
        for option in question.get("options").and_then(|o| o.as_array()).into_iter().flatten() {
            let label = option.get("label").and_then(|l| l.as_str()).unwrap_or_default();
            let picked = !label.is_empty() && answer.contains(&format!("\"{label}\""));
            card = card.child(
                row()
                    .gap(spacing::SMALL)
                    .child(icon(s, if picked { "check-circle" } else { "circle" }, 12.0))
                    .child(caption(label.to_owned()).color(color(if picked { dark::text::PRIMARY } else { dark::text::SECONDARY })))
                    .children(option.get("description").and_then(|d| d.as_str()).map(|d| caption(d.to_owned()).color(color(dark::text::MUTED)).truncate())),
            );
        }
    }
    Some(card)
}

fn item_text(item: &Item) -> String {
    match item {
        Item::User(t) | Item::Assistant(t) => (*t).to_owned(),
        Item::Note(t) => t.clone(),
        Item::Tools(calls) => calls
            .iter()
            .map(|(tool, input, result)| format!("{} {} {}", tool_summary(tool, input), String::from_utf8_lossy(input), result.map_or("", |r| r.0)))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

fn viewer_view(s: &AppState, panel: El, viewer: &Viewer) -> El {
    let Some(manifest) = viewer.listing.manifest.as_ref() else { return panel };
    let header = col()
        .gap(2.0)
        .child(row().gap(spacing::SMALL).center_y().child(logo(s, manifest.session.agent, 18.0)).child(title(&manifest.session.title)))
        .child(caption(format!(
            "Shared by @{} {} · {} · read-only",
            manifest.sender.github_login,
            ago(manifest.shared_at_unix_ms),
            manifest.code.head_branch
        )));
    let query = viewer.query.text.trim().to_lowercase();
    let search = field(&viewer.query, "shared-viewer-search", "Search the conversation").single_line().on_edit(|s: &mut AppState| match &mut s.sharing.sheet {
        Some(Sheet::View(viewer)) => &mut viewer.query,
        _ => unreachable!("edited only while the viewer is open"),
    });
    let mut body = col().key("shared-viewer-body").w_full().gap(spacing::MEDIUM).scroll(rune::ScrollSpec::default()).h(560.0);
    let mut matches = 0;
    match &viewer.entries {
        None => body = body.child(caption("Reading the transcript…")),
        Some(Err(error)) => body = body.child(caption(error.clone()).color(color(dark::status::CRASHED)).wrap()),
        Some(Ok(entries)) => {
            for (index, item) in layout(entries).iter().enumerate() {
                let hit = !query.is_empty() && item_text(item).to_lowercase().contains(&query);
                matches += usize::from(hit);
                let mut el = match item {
                    Item::User(t) => col()
                        .w_full()
                        .padding(spacing::SMALL)
                        .radius(radii::SMALL)
                        .fill(color(dark::accent::OCEAN).alpha(0.14))
                        .child(text(t.replace("<worktree>/", "")).wrap()),
                    Item::Assistant(t) => col().w_full().child(markdown::view(&t.replace("<worktree>/", ""))),
                    Item::Note(t) => caption(t.clone()).color(color(dark::text::MUTED)).wrap(),
                    Item::Tools(calls) => tools_view(s, index, calls, viewer.expanded.contains(&index) || hit),
                };
                if hit {
                    el = el.border(borders::THIN, color(dark::status::WAITING).alpha(0.7));
                }
                body = body.child(el.key(format!("shared-viewer-item-{index}")));
            }
        }
    }
    if !query.is_empty() {
        let needle = query.clone();
        let ink = color(dark::status::WAITING).alpha(0.45);
        body = body.highlight_texts(move |t| {
            let lower = t.to_lowercase();
            if lower.len() != t.len() {
                return Vec::new();
            }
            lower.match_indices(&needle).map(|(at, m)| rune::text::TextHighlight::new(at..at + m.len(), ink)).collect::<Vec<_>>()
        });
    }
    let mut actions = row().w_full().justify_end().gap(spacing::SMALL);
    if viewer.project_id.is_some() {
        let listing = viewer.listing.clone();
        actions = actions.child(button("shared-viewer-take-over", "Take Over…").on_press_tx(move |s: &mut AppState, tx| {
            let project_id = match &s.sharing.sheet {
                Some(Sheet::View(viewer)) => viewer.project_id.clone(),
                _ => None,
            };
            open_import(s, project_id, tx);
            begin_take_over(s, listing.clone());
        }));
    }
    panel
        .key("shared-viewer")
        .label("Shared session")
        .role("dialog")
        .focusable(true)
        .child(header)
        .child(row().w_full().gap(spacing::SMALL).center_y().child(search.grow(1.0)).children((!query.is_empty()).then(|| caption(plural(matches, "match", "matches")))))
        .child(body)
        .child(actions.child(button("shared-viewer-close", "Close").on_press_tx(AppState::dismiss_overlay)))
}

fn tools_view(s: &AppState, index: usize, calls: &[(&str, &[u8], Option<(&str, bool)>)], expanded: bool) -> El {
    if let [(tool, input, result)] = calls {
        if *tool == "AskUserQuestion" {
            if let Some(card) = question_card(s, input, result.map(|r| r.0)) {
                return card;
            }
        }
    }
    let failed = calls.iter().filter(|c| c.2.is_some_and(|r| r.1)).count();
    let mut label = plural(calls.len(), "tool call", "tool calls");
    if failed > 0 {
        label.push_str(&format!(" · {failed} failed"));
    }
    let mut group = col()
        .w_full()
        .gap(2.0)
        .child(
            button_content(format!("shared-viewer-tools-{index}"), &label)
                .fill(rune::Color::TRANSPARENT)
                .child(icon(s, if expanded { "chevron-down" } else { "chevron-right" }, 11.0))
                .child(caption(label.clone()))
                .on_press(move |s: &mut AppState| {
                    if let Some(Sheet::View(viewer)) = &mut s.sharing.sheet {
                        if !viewer.expanded.remove(&index) {
                            viewer.expanded.insert(index);
                        }
                    }
                }),
        );
    if !expanded {
        return group;
    }
    for (tool, input, result) in calls {
        let failed = result.is_some_and(|r| r.1);
        let mut call = col()
            .w_full()
            .gap(2.0)
            .padding(spacing::SMALL)
            .radius(radii::SMALL)
            .fill(color(dark::surfaces::PANEL))
            .child(rune::text(tool_summary(tool, input)).font(theme::MONO_CAPTION).color(color(if failed { dark::status::CRASHED } else { dark::text::PRIMARY })).truncate());
        if let Some((output, _)) = result {
            let shown: String = output.lines().take(12).collect::<Vec<_>>().join("\n");
            if !shown.trim().is_empty() {
                call = call.child(rune::text(shown).font(theme::MONO_CAPTION).color(color(dark::text::SECONDARY)).wrap());
            }
        }
        group = group.child(call);
    }
    group
}

// MARK: - Badges and prompts

/// "Shared" on the sender's row, "from @login" on a taken-over one.
pub(crate) fn badge(session: &CoreSessionRecord) -> Option<El> {
    let label = if session.share.is_some() {
        "Shared".to_string()
    } else {
        format!("from @{}", session.shared_from.as_ref()?.sender_login)
    };
    Some(
        caption(label)
            .font(rune::TextStyle::new(10.0, 600.0).family(theme::BODY.family))
            .color(color(dark::accent::OCEAN))
            .px(5.0)
            .py(1.0)
            .radius(radii::SMALL)
            .fill(color(dark::accent::OCEAN).alpha(0.14)),
    )
}

/// The collaborative-project prompt: the selected session's branch has an
/// open pull request and the session isn't linked to one yet.
pub(crate) fn banner(s: &AppState) -> Option<El> {
    let session = s.sessions.iter().find(|row| Some(&row.id) == s.selected.as_ref())?;
    let collaborative = session.project_id.as_ref().and_then(|id| s.projects.iter().find(|p| &p.id == id)).is_some_and(|p| p.is_collaborative);
    let pr = share_pull_request_to_offer(session.clone(), collaborative, super::inspector_checks::open_pull_request(s, &session.id))?;
    if unavailable_reason(s, session).is_some() {
        return None;
    }
    let (share_id, dismiss_id) = (session.id.clone(), session.id.clone());
    Some(
        row()
            .key("share-prompt")
            .role("status")
            .w_full()
            .center_y()
            .gap(spacing::SMALL)
            .padding(spacing::SMALL)
            .fill(color(dark::accent::OCEAN).alpha(0.12))
            .child(caption(format!("Pull request #{pr} is open. Share this session so reviewers can read how it was built?")).grow(1.0).wrap())
            .child(button("share-prompt-share", "Share…").on_press_tx(move |s: &mut AppState, tx| open_share(s, &share_id, tx)))
            .child(button("share-prompt-dismiss", "Not Now").on_press(move |s: &mut AppState| {
                let share = s.sessions.iter().find(|row| row.id == dismiss_id).and_then(|row| row.share.clone());
                s.request(Request::SaveShare { id: dismiss_id.clone(), share, dismissed_pr: Some(pr) });
            })),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    #[test]
    fn viewer_groups_consecutive_tool_calls_and_pairs_their_results() {
        let t = UNIX_EPOCH;
        let tool = |id: &str, input: &str| CanonicalEntry::ToolUse { id: id.into(), tool: "Bash".into(), input: input.as_bytes().to_vec(), timestamp: t };
        let result = |id: &str, failed| CanonicalEntry::ToolResult { tool_use_id: id.into(), output: "ok".into(), is_error: failed, timestamp: t };
        let entries = vec![
            CanonicalEntry::UserMessage { text: "fix it".into(), timestamp: t },
            tool("a", r#"{"command":"ls <worktree>/src"}"#),
            result("a", false),
            tool("b", r#"{"command":"make"}"#),
            result("b", true),
            CanonicalEntry::AssistantMessage { text: "done".into(), timestamp: t },
        ];
        let items = layout(&entries);
        assert_eq!(items.len(), 3);
        let Item::Tools(calls) = &items[1] else { panic!("tool calls are grouped") };
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1].2, Some(("ok", true)));
        assert_eq!(tool_summary(calls[0].0, calls[0].1), "Bash  ls src");
    }
}
