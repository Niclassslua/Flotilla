use super::*;
use flotilla_core::{
    agents::agent_descriptor,
    domain::SessionMode,
    project::issues::{self, IssueSummary},
    store::CoreIssueLinkRecord,
};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

pub(crate) enum Attachment {
    Path(String),
    ClipboardPng(Vec<u8>),
}

pub(crate) fn attachment_directory(support_dir: &str, session_id: &str) -> Option<PathBuf> {
    uuid::Uuid::parse_str(session_id).ok()?;
    Some(Path::new(support_dir).join("attachments").join(session_id))
}

fn clipboard_filename(index: usize) -> String {
    format!("clipboard-image-{}.png", index + 1)
}

pub(crate) fn goal_with_attachments(
    goal: &str,
    attachments: &[Attachment],
    directory: &Path,
) -> String {
    if attachments.is_empty() {
        return goal.to_owned();
    }
    let references = attachments
        .iter()
        .enumerate()
        .map(|(index, attachment)| {
            let path = match attachment {
                Attachment::Path(path) => PathBuf::from(path),
                Attachment::ClipboardPng(_) => directory.join(clipboard_filename(index)),
            };
            format!(
                "@{}",
                path.to_string_lossy()
                    .replace('\\', "\\\\")
                    .replace(' ', "\\ ")
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    if goal.trim().is_empty() {
        format!("Attachments:\n{references}")
    } else {
        format!("{goal}\n\nAttachments:\n{references}")
    }
}

pub(crate) fn save_clipboard_images(
    attachments: &[Attachment],
    directory: &Path,
) -> io::Result<bool> {
    if !attachments
        .iter()
        .any(|item| matches!(item, Attachment::ClipboardPng(_)))
    {
        return Ok(false);
    }
    fs::create_dir_all(
        directory
            .parent()
            .expect("session attachment directory has a parent"),
    )?;
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(directory)?;
    let result = (|| {
        for (index, item) in attachments.iter().enumerate() {
            if let Attachment::ClipboardPng(bytes) = item {
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(directory.join(clipboard_filename(index)))?
                    .write_all(bytes)?;
            }
        }
        Ok(true)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(directory);
    }
    result
}

fn attach_path(s: &mut AppState, path: String) {
    if !s.busy
        && !path.is_empty()
        && !s
            .attachments
            .iter()
            .any(|item| matches!(item, Attachment::Path(existing) if existing == &path))
    {
        s.attachments.push(Attachment::Path(path));
    }
}

fn attach_files(s: &mut AppState, paths: &[PathBuf], _: &mut crate::Tx) {
    for path in paths {
        if path.is_file() {
            if let Some(path) = path.to_str() {
                attach_path(s, path.to_owned());
            }
        }
    }
}

fn attach_paste(s: &mut AppState, content: &rune::ClipboardContent, tx: &mut crate::Tx) -> bool {
    if s.busy {
        return false;
    }
    if !content.files().is_empty() {
        attach_files(s, content.files(), tx);
        true
    } else if let Some(image) = content.image() {
        let bytes = s
            .attachments
            .iter()
            .filter_map(|item| match item {
                Attachment::ClipboardPng(bytes) => Some(bytes.len()),
                _ => None,
            })
            .sum::<usize>();
        if bytes + image.png().len() <= 32 * 1024 * 1024 {
            s.attachments
                .push(Attachment::ClipboardPng(image.png().to_vec()));
        } else {
            s.message = Some(
                "Pasted images can total up to 32 MB. Remove an image or attach it by path.".into(),
            );
        }
        true
    } else {
        false
    }
}

#[derive(Default)]
pub(crate) struct LauncherIssuePicker {
    pub(crate) open: bool,
    pub(crate) query: TextEdit,
    pub(crate) results: Option<Result<Vec<IssueSummary>, String>>,
    rx: Option<Receiver<Result<Vec<IssueSummary>, String>>>,
}

impl LauncherIssuePicker {
    pub(crate) fn load(&mut self, root_path: String) {
        let query = self.query.text.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.results = None;
        std::thread::spawn(move || {
            let res = issues::open_issues(&root_path, &query).map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
    }

    pub(crate) fn poll(&mut self) -> bool {
        let Some(rx) = &self.rx else {
            return false;
        };
        match rx.try_recv() {
            Ok(res) => {
                self.rx = None;
                self.results = Some(res);
                true
            }
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                self.results = Some(Err("Issue loader stopped".into()));
                true
            }
            Err(TryRecvError::Empty) => false,
        }
    }
}

pub(super) fn view(s: &AppState) -> El {
    let descriptor = agent_descriptor(s.draft.agent);
    let project = s
        .projects
        .iter()
        .find(|project| Some(&project.id) == s.draft.project_id.as_ref());
    let supports_worktree = s.draft.supports_worktree(&s.directory.text);
    let is_worktree = s.draft.new_worktree && supports_worktree;
    let is_general = project.is_none() && s.is_general_directory(&s.directory.text);

    // 1. Workspace tile
    let mut workspace = col().w_full().gap(spacing::SMALL);
    let mut workspace_options = vec![("General".to_owned(), None)];
    workspace_options.extend(
        s.projects
            .iter()
            .map(|project| (project.name.clone(), Some(project.id.clone()))),
    );
    let workspace_label = project.map_or_else(
        || {
            if is_general {
                "General"
            } else {
                std::path::Path::new(s.directory.text.trim())
                    .file_name()
                    .and_then(|name| name.to_str())
                    .filter(|name| !name.is_empty())
                    .unwrap_or("Custom folder")
            }
        },
        |project| project.name.as_str(),
    );
    if let Some((issue, _)) = &s.issue_draft {
        workspace = workspace.child(caption(workspace_label)).child(
            row()
                .w_full()
                .center_y()
                .gap(spacing::X_SMALL)
                .child(
                    caption(format!("Linked issue #{} · {}", issue.number, issue.title))
                        .key("launcher-linked-issue")
                        .grow(1.0)
                        .wrap(),
                )
                .child(
                    button("launcher-clear-issue", "×").on_press(|s: &mut AppState| {
                        if let Some((_, previous_goal)) = s.issue_draft.take() {
                            s.goal = previous_goal;
                        }
                    }),
                ),
        );
    } else {
        workspace = workspace
            .child(picker(
                s,
                "project",
                "Workspace",
                workspace_label,
                workspace_options,
                |s, id| {
                    let project = id.as_ref().and_then(|id| {
                        s.projects.iter().find(|project| &project.id == id).cloned()
                    });
                    s.select_draft_project(project.as_ref());
                    s.launcher_issues.open = false;
                    if let Some(project) = project {
                        s.directory = TextEdit::new(&project.root_path);
                    } else {
                        s.directory = TextEdit::new(&s.general_directory_string());
                    }
                },
            ));
        // A project fixes the directory; only a general or custom folder is typed.
        if project.is_none() {
            workspace = workspace.child(
                field(&s.directory, "directory", "Working directory")
                    .single_line()
                    .font(theme::MONO_CAPTION)
                    .padding(spacing::X_SMALL)
                    .on_edit(|s: &mut AppState| &mut s.directory),
            );
        }
    }
    let mut issue_section = col().w_full().gap(spacing::X_SMALL);
    // Attach without the keyboard: the same path as drop and paste.
    let mut triggers = row().center_y().gap(spacing::X_SMALL).child(
        button_content("launcher-attach", "Attach Files…")
            .help("Attach Files…")
            .fill(rune::Color::TRANSPARENT)
            .disabled(s.busy)
            .child(icon(s, "paperclip", 12.0).pixels_tint(color(dark::text::MUTED)))
            .on_press_tx(|_: &mut AppState, tx| {
                tx.open_files(
                    rune::FileDialogOptions::default(),
                    |s: &mut AppState, result, tx| match result {
                        Ok(Some(paths)) => attach_files(s, &paths, tx),
                        Err(error) => s.message = Some(error.to_string()),
                        Ok(None) => {}
                    },
                );
            }),
    );
    if s.issue_draft.is_none() {
        if let Some(proj) = project {
            let root = proj.root_path.clone();
            triggers = triggers.child(
                button_content("launcher-from-issue", "From Issue…")
                    .fill(rune::Color::TRANSPARENT)
                    .child(caption("#").font(theme::MONO_CAPTION).color(color(dark::text::MUTED)))
                    .child(caption("From Issue…").color(color(dark::text::MUTED)))
                    .on_press(move |s: &mut AppState| {
                        s.launcher_issues.open = !s.launcher_issues.open;
                        if s.launcher_issues.open
                            && s.launcher_issues.results.is_none()
                            && !s.fixture
                        {
                            s.launcher_issues.load(root.clone());
                        }
                    }),
            );
            if s.launcher_issues.open {
                let search_root = proj.root_path.clone();
                let mut issue_box = col()
                    .key("launcher-issue-picker")
                    .w_full()
                    .gap(spacing::X_SMALL)
                    .padding(spacing::SMALL)
                    .fill(color(dark::surfaces::ELEVATED))
                    .radius(radii::SMALL)
                    .child(
                        row()
                            .w_full()
                            .gap(spacing::X_SMALL)
                            .child(
                                field(
                                    &s.launcher_issues.query,
                                    "launcher-issue-search",
                                    "Search issues…",
                                )
                                .single_line()
                                .grow(1.0)
                                .on_edit(|s: &mut AppState| &mut s.launcher_issues.query),
                            )
                            .child(button("launcher-issue-refresh", "Go").on_press(
                                move |s: &mut AppState| {
                                    if !s.fixture {
                                        s.launcher_issues.load(search_root.clone());
                                    }
                                },
                            )),
                    );
                match &s.launcher_issues.results {
                    None => issue_box = issue_box.child(caption("Loading issues…")),
                    Some(Err(err)) => {
                        issue_box =
                            issue_box.child(caption(err).color(color(dark::status::CRASHED)))
                    }
                    Some(Ok(list)) => {
                        let mut scroll = col()
                            .w_full()
                            .max_h(140.0)
                            .scroll(rune::ScrollSpec::default())
                            .gap(2.0);
                        for item in list.iter().take(20) {
                            let number = item.number;
                            let title = item.title.clone();
                            let url = item.url.clone();
                            scroll = scroll.child(
                                button(
                                    format!("launcher-issue-{}", item.number),
                                    &format!("#{} {}", item.number, item.title),
                                )
                                .w_full()
                                .on_press(
                                    move |s: &mut AppState| {
                                        let goal_text = format!("Resolve issue #{number}: {title}");
                                        let previous_goal = std::mem::replace(
                                            &mut s.goal,
                                            TextEdit::new(&goal_text),
                                        );
                                        s.issue_draft = Some((
                                            CoreIssueLinkRecord {
                                                number,
                                                title: title.clone(),
                                                url: url.clone(),
                                            },
                                            previous_goal,
                                        ));
                                        s.launcher_issues.open = false;
                                    },
                                ),
                            );
                        }
                        issue_box = issue_box.child(scroll);
                    }
                }
                issue_section = issue_section.child(issue_box);
            }
        }
    }
    let issue_section = col().w_full().gap(spacing::X_SMALL).child(triggers).child(issue_section);
    if !is_worktree && supports_worktree {
        workspace = workspace.child(
            caption("Shared checkout — concurrent sessions can conflict.")
                .color(color(dark::status::WAITING))
                .wrap(),
        );
    }
    workspace = workspace.child(el().grow(1.0)).child(
        segmented()
            .w_full()
            .opacity(if supports_worktree { 1.0 } else { 0.45 })
            .child(
                segment("main-checkout", "Checkout", !is_worktree)
                    .disabled(!supports_worktree)
                    .on_press(|s: &mut AppState| s.draft.new_worktree = false),
            )
            .child(
                segment("new-worktree", "Worktree", is_worktree)
                    .disabled(!supports_worktree)
                    .on_press(|s: &mut AppState| {
                        if s.draft.supports_worktree(&s.directory.text) {
                            s.draft.new_worktree = true;
                        }
                    }),
            ),
    );
    let workspace_tile = tile("Workspace", workspace);

    // 2. Agent tile
    let mut agents = row().gap(spacing::X_SMALL).w_full();
    for agent in [
        AgentKind::ClaudeCode,
        AgentKind::CodexCli,
        AgentKind::OpenCode,
        AgentKind::Antigravity,
    ]
    .into_iter()
    .filter(|agent| flotilla_core::onboarding::enabled_agents(&s.settings.values.session_defaults).contains(agent))
    {
        let enabled = s.agents.contains(&agent);
        let mut segment =
            button_content(format!("agent-{}", agent.case_name()), agent.display_name())
                .grow(1.0)
                .center()
                .padding(spacing::X_SMALL)
                .border(
                    borders::THIN,
                    color(if s.draft.agent == agent {
                        dark::accent::OCEAN
                    } else {
                        dark::stroke::SUBTLE
                    }),
                )
                .child(logo(s, agent, layout::sidebar::ICON_SIZE));
        if enabled {
            segment = segment.on_press(move |s: &mut AppState| {
                s.draft.select_agent(agent);
                s.picker = None;
            });
        } else {
            segment = segment.disabled(true).focusable(false).opacity(0.45);
        }
        agents = agents.child(segment);
    }
    use super::models;
    let (agent, sub) = (s.draft.agent, s.settings.values.open_code_subscription);
    let model = s.draft.model.as_deref();
    let models = std::iter::once(("Default".to_owned(), None)).chain(
        models::model_choices(&s.models, agent, sub, s.draft.effort)
            .into_iter()
            .map(|(name, slug)| (name, Some(slug))),
    );
    let mut choices = row().w_full().gap(spacing::X_SMALL).child(picker(
        s,
        "model",
        "Model",
        &models::model_label(&s.models, agent, sub, model),
        models,
        |s, value| {
            let sub = s.settings.values.open_code_subscription;
            s.draft.effort = models::clamp(&s.models, s.draft.agent, sub, value.as_deref(), s.draft.effort);
            s.draft.model = value;
        },
    ).w(0.0).grow(1.0));
    let efforts = models::effort_choices(&s.models, agent, sub, model);
    if !efforts.is_empty() {
        let effort = models::current_effort(&s.models, agent, sub, model, s.draft.effort)
            .map(|level| descriptor.effort_label(level))
            .unwrap_or_else(|| "Default".into());
        choices = choices.child(picker(
            s,
            "effort",
            "Effort",
            &effort,
            std::iter::once(("Default".to_owned(), None))
                .chain(efforts.into_iter().map(|(label, level)| (label, Some(level)))),
            |s, value| {
                let sub = s.settings.values.open_code_subscription;
                if let Some(model) =
                    models::baked_model_for_effort(&s.models, s.draft.agent, sub, s.draft.model.as_deref(), value)
                {
                    s.draft.model = model;
                }
                s.draft.effort = value;
            },
        ).w(0.0).grow(1.0));
    }
    let agent_tile = tile(
        "Agent",
        col()
            .w_full()
            .gap(spacing::SMALL)
            .child(
                row()
                    .center_y()
                    .gap(spacing::SMALL)
                    .child(logo(s, s.draft.agent, layout::sidebar::ICON_SIZE))
                    .child(text(s.draft.agent.display_name()).font(theme::LABEL)),
            )
            .child(agents)
            .child(choices),
    );

    // 3. Launch tile
    let checkout_title = if is_worktree {
        "New worktree"
    } else if is_general {
        "Scratch folder"
    } else {
        "Main checkout"
    };
    let dir_preview = if s.directory.text.trim().is_empty() {
        "No directory selected".to_owned()
    } else if is_worktree {
        format!("{} (new worktree)", s.directory.text.trim())
    } else {
        s.directory.text.trim().to_owned()
    };
    let cmd_preview = command_preview(s);
    let mode = choice("mode-plan", "Plan", s.draft.mode == SessionMode::Plan)
        .checked(s.draft.mode == SessionMode::Plan)
        .on_press(|s: &mut AppState| {
            s.draft.mode = if s.draft.mode == SessionMode::Plan {
                SessionMode::Act
            } else {
                SessionMode::Plan
            };
        });
    let launch_tile = tile(
        "Launch",
        col()
            .w_full()
            .grow(1.0)
            .gap(spacing::SMALL)
            .child(
                col()
                    .key("launch-summary")
                    .w_full()
                    .gap(4.0)
                    .child(text(checkout_title).font(theme::LABEL))
                    .child(caption(dir_preview).font(theme::MONO_CAPTION).truncate())
                    .child(
                        caption(format!("$ {cmd_preview}"))
                            .font(theme::MONO_CAPTION)
                            .color(color(dark::text::SECONDARY))
                            .truncate(),
                    ),
            )
            .child(el().grow(1.0))
            .child(row().child(mode)),
    );

    let tiles = row()
        .w_full()
        .gap(spacing::MEDIUM)
        .child(workspace_tile)
        .child(agent_tile)
        .child(launch_tile);

    let mut body = col()
        .w_full()
        .min_h(0.0)
        .gap(layout::modal::FIELD_SPACING)
        .scroll(rune::ScrollSpec::default())
        .child(
            field(&s.goal, "goal", "Describe the outcome…")
                .h(56.0)
                .padding(0.0)
                .fill(rune::Color::TRANSPARENT)
                .border(0.0, rune::Color::TRANSPARENT)
                .font(rune::TextStyle::new(20.0, 300.0).family(theme::BODY.family))
                .on_edit(|s: &mut AppState| &mut s.goal)
                .on_input_paste(attach_paste),
        )
        .child(issue_section);

    if !s.attachments.is_empty() {
        let mut strip = row().w_full().flex_wrap().gap(spacing::X_SMALL);
        for (idx, attachment) in s.attachments.iter().enumerate() {
            let name = match attachment {
                Attachment::Path(path) => Path::new(path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(path)
                    .to_owned(),
                Attachment::ClipboardPng(_) => clipboard_filename(idx),
            };
            strip = strip.child(
                row()
                    .center_y()
                    .gap(4.0)
                    .px(6.0)
                    .py(3.0)
                    .radius(radii::SMALL)
                    .fill(color(dark::surfaces::PANEL))
                    .child(caption(&name).font(theme::MONO_CAPTION))
                    .child(
                        button(format!("launcher-remove-attachment-{idx}"), "×")
                            .help(format!("Remove {name}"))
                            .disabled(s.busy)
                            .on_press(move |s: &mut AppState| {
                                if idx < s.attachments.len() {
                                    s.attachments.remove(idx);
                                }
                            }),
                    ),
            );
        }
        body = body.child(strip);
    }

    body = body.child(tiles);

    if let Some(message) = &s.message {
        body = body.child(
            col()
                .key("launcher-error-banner")
                .w_full()
                .padding(spacing::SMALL)
                .radius(radii::SMALL)
                .fill(color(dark::status::CRASHED).alpha(0.16))
                .border(borders::THIN, color(dark::status::CRASHED).alpha(0.5))
                .child(
                    caption(message)
                        .role("status")
                        .color(color(dark::status::CRASHED))
                        .wrap(),
                ),
        );
    }

    col()
        .key("create-session-modal")
        .role("dialog")
        .label("New Session")
        .on_drop_files(attach_files)
        .on_paste_content(|s: &mut AppState, content, tx| {
            attach_paste(s, content, tx);
        })
        .w(740.0)
        .max_h(layout::modal::MAX_HEIGHT + 60.0)
        .padding(spacing::X_LARGE)
        .gap(layout::modal::FIELD_SPACING)
        .fill(color(dark::surfaces::ELEVATED))
        .radius(radii::LARGE)
        .border(borders::THIN, color(dark::stroke::SUBTLE))
        .child(body)
        .child(footer(s))
}

/// Shortcut legend on the left, Launch & Stay and the filled Launch on the right.
fn footer(s: &AppState) -> El {
    let cmd = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
    let shift_cmd = if cfg!(target_os = "macos") { "⇧⌘" } else { "Ctrl+Shift+" };
    let hint = |value: String| caption(value).color(color(dark::text::MUTED));
    row()
        .w_full()
        .center_y()
        .gap(spacing::SMALL)
        .child(hint(format!(
            "↩ new line · {cmd}V paste image · {cmd}↩ launch from any control"
        )))
        .child(el().grow(1.0))
        .child(
            button_content("create-session-stay", "Launch & Stay")
                .help(format!("Launch & Stay ({shift_cmd}↩)"))
                .gap(spacing::SMALL)
                .px(spacing::MEDIUM)
                .py(6.0)
                .border(borders::THIN, color(dark::stroke::SUBTLE))
                .disabled(s.busy)
                .child(text("Launch & Stay").font(theme::LABEL))
                .child(hint(format!("{shift_cmd}↩")))
                .on_press(|s: &mut AppState| s.create_with_stay(true)),
        )
        .child(
            button_content("create-session", "Launch")
                .help(format!("Launch ({cmd}↩)"))
                .gap(spacing::SMALL)
                .px(spacing::MEDIUM)
                .py(6.0)
                .fill(color(dark::accent::OCEAN))
                .hover_fill(color(dark::accent::OCEAN).alpha(0.85))
                .disabled(s.busy)
                .child(text("Launch").font(theme::LABEL).color(rune::Color::WHITE))
                .child(caption("↩").color(rune::Color::WHITE).opacity(0.8))
                .on_press(|s: &mut AppState| s.create_with_stay(false)),
        )
}

fn tile(title: &str, content: El) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .padding(spacing::MEDIUM)
        .gap(spacing::SMALL)
        .fill(color(dark::surfaces::PANEL).alpha(0.65))
        .radius(radii::MEDIUM)
        .border(borders::THIN, color(dark::stroke::SUBTLE))
        .child(caption(title.to_uppercase()).color(color(dark::text::SECONDARY)))
        .child(content)
}

fn command_preview(s: &AppState) -> String {
    let descriptor = agent_descriptor(s.draft.agent);
    let mut parts = vec![descriptor.binary_name.clone()];
    if let Some(model) = &s.draft.model {
        parts.push(format!("--model {model}"));
    }
    if descriptor.supports_effort() && !s.draft.agent.bakes_effort_into_model_slug() {
        if let Some(effort) = s.draft.effort {
            parts.push(format!(
                "--effort {}",
                descriptor.effort_label(effort).to_lowercase()
            ));
        }
    }
    if s.draft.mode == SessionMode::Plan {
        parts.push("(plan)".into());
    }
    parts.join(" ")
}

fn choice(key: &str, label: &str, selected: bool) -> El {
    button(key, label).border(
        borders::THIN,
        color(if selected {
            dark::accent::OCEAN
        } else {
            dark::stroke::SUBTLE
        }),
    )
}

fn picker<T: Clone + 'static>(
    s: &AppState,
    key: &'static str,
    label: &str,
    current: &str,
    options: impl IntoIterator<Item = (String, T)>,
    choose: fn(&mut AppState, T),
) -> El {
    let mut picker = col().w_full().gap(spacing::X_SMALL).child(
        button(format!("{key}-picker"), &format!("{label} · {current}"))
            .w_full()
            .on_press(move |s: &mut AppState| {
                s.picker = if s.picker == Some(key) {
                    None
                } else {
                    Some(key)
                }
            }),
    );
    if s.picker == Some(key) {
        let mut menu = col()
            .w_full()
            .max_h(layout::terminal::MIN_HEIGHT / 2.0)
            .scroll(rune::ScrollSpec::default())
            .gap(spacing::X_SMALL);
        for (index, (name, value)) in options.into_iter().enumerate() {
            menu = menu.child(
                button(format!("{key}-option-{index}"), &name)
                    .w_full()
                    .on_press(move |s: &mut AppState| {
                        choose(s, value.clone());
                        s.picker = None;
                    }),
            );
        }
        picker = picker.child(menu);
    }
    picker
}

#[cfg(test)]
mod attachment_tests {
    use super::*;

    #[test]
    fn clipboard_image_is_saved_where_the_launch_prompt_points() {
        let root = std::env::temp_dir().join(format!("rune attachments {}", uuid::Uuid::new_v4()));
        let id = uuid::Uuid::new_v4().to_string();
        let directory = attachment_directory(root.to_str().unwrap(), &id).unwrap();
        let bytes = include_bytes!("../../assets/sailboat.fill.png").to_vec();
        let attachments = vec![
            Attachment::Path("/tmp/Existing image.png".into()),
            Attachment::ClipboardPng(bytes.clone()),
        ];
        let saved = save_clipboard_images(&attachments, &directory);
        let file = directory.join("clipboard-image-2.png");
        let actual = fs::read(&file);
        let _ = fs::remove_dir_all(&root);
        assert!(saved.unwrap());
        assert_eq!(actual.unwrap(), bytes);
        let goal = goal_with_attachments("Review the image", &attachments, &directory);
        assert!(goal.starts_with("Review the image\n\nAttachments:\n@/tmp/Existing\\ image.png\n"));
        assert!(goal.ends_with(&format!("@{}", file.to_string_lossy().replace(' ', "\\ "))));
    }
}
