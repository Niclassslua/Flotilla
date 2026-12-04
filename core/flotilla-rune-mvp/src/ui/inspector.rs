use super::*;
use flotilla_core::git::FileDiff;

pub(super) fn view(s: &AppState) -> El {
    let mut body = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .gap(spacing::MEDIUM);
    match &s.diff {
        None => body = body.child(caption("Loading changes…")),
        Some(Err(error)) => body = body.child(caption(format!("Git error: {error}")).wrap()),
        Some(Ok(changes)) => {
            if changes.staged.is_empty()
                && changes.unstaged.is_empty()
                && changes.untracked.is_empty()
            {
                body = body.child(caption("No changes"));
            }
            for (name, files) in [
                ("Staged", &changes.staged),
                ("Unstaged", &changes.unstaged),
                ("Untracked", &changes.untracked),
            ] {
                if files.is_empty() {
                    continue;
                }
                let mut section = col()
                    .gap(spacing::SMALL)
                    .child(text(name).font(theme::LABEL));
                for file in files {
                    section = section.child(diff_file(file));
                }
                body = body.child(section);
            }
        }
    }
    col()
        .key("changes-inspector")
        .w(layout::sidebar::WIDTH)
        .h_full()
        .padding(spacing::SMALL)
        .gap(spacing::SMALL)
        .fill(color(dark::surfaces::PANEL))
        .border_sides([0.0, 0.0, 0.0, borders::THIN], color(dark::stroke::SUBTLE))
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(text("Changes").font(theme::LABEL))
                .child(
                    button_content("close-diff", "Close Changes")
                        .child(icon(
                            s,
                            theme::icon_map::XMARK,
                            theme::typography::caption::SIZE,
                        ))
                        .on_press(|s: &mut AppState| s.inspector_open = false),
                ),
        )
        .child(body)
}

fn diff_file(file: &FileDiff) -> El {
    let mut body = col().w_full().gap(spacing::X_SMALL).child(
        caption(&file.path)
            .font(theme::MONO_CAPTION)
            .truncate_middle(),
    );
    for hunk in &file.hunks {
        body = body.child(caption(&hunk.header).font(theme::MONO_CAPTION).truncate());
        for (old, new) in side_by_side(&hunk.lines) {
            let paint = |line: String, prefix, ink| {
                let style = if line.starts_with(prefix) {
                    ink
                } else {
                    dark::text::SECONDARY
                };
                caption(line)
                    .font(theme::MONO_CAPTION)
                    .color(color(style))
                    .min_w(0.0)
                    .w(0.0)
                    .grow(1.0)
                    .wrap_anywhere()
            };
            body = body.child(
                row()
                    .w_full()
                    .gap(spacing::X_SMALL)
                    .child(paint(old, '-', dark::diff::REMOVED))
                    .child(paint(new, '+', dark::diff::ADDED)),
            );
        }
    }
    body
}
pub(crate) fn side_by_side(lines: &[String]) -> Vec<(String, String)> {
    let mut result = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].starts_with('-') || lines[i].starts_with('+') {
            let mut removed = Vec::new();
            let mut added = Vec::new();
            while i < lines.len() && (lines[i].starts_with('-') || lines[i].starts_with('+')) {
                if lines[i].starts_with('-') {
                    removed.push(lines[i].clone());
                } else {
                    added.push(lines[i].clone());
                }
                i += 1;
            }
            for n in 0..removed.len().max(added.len()) {
                result.push((
                    removed.get(n).cloned().unwrap_or_default(),
                    added.get(n).cloned().unwrap_or_default(),
                ));
            }
        } else {
            result.push((lines[i].clone(), lines[i].clone()));
            i += 1;
        }
    }
    result
}
