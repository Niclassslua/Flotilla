//! Cursor Agent: the phone mirrors the dialog Cursor itself shows and answers
//! with the keys a person would press (docs/probe-cursor-companion.md).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use flotilla_core::hooks::config::{CURSOR_FOLLOWUP_SUFFIX, event_file_path};
use flotilla_core::hooks::screen::{CursorDialog, parse_cursor_dialog};

use super::{Adapter, Ctx, TERMINAL_DIALOG_OPEN};
use crate::bridge::plan_title;
use crate::model::{Answer, Card, Kind, Outcome, Permission, Plan};
use crate::transcript::Transcript;

pub struct Cursor {
    ctx: Arc<Ctx>,
    /// Prompts sent mid-turn. The `stop` hook hands them to Cursor, so nothing
    /// is typed into a composer someone may be using.
    followups: PathBuf,
    open: Mutex<Option<(CursorDialog, Card)>>,
}

fn dialog(screen: &str) -> Option<CursorDialog> {
    parse_cursor_dialog(screen.into())
}

/// The composer row: the last `→` line.
fn composer(screen: &str) -> Option<&str> {
    screen.lines().rev().map(str::trim).find(|line| line.starts_with("→ "))
}

/// Text typed into the composer, unless it only shows its placeholder.
fn draft(screen: &str) -> Option<&str> {
    let text = composer(screen)?.trim_start_matches('→').trim();
    let placeholder = ["Add a follow-up", "Plan, search, build anything"].iter().any(|hint| text.starts_with(hint));
    (!text.is_empty() && !placeholder).then_some(text)
}

/// "ctrl+c to stop" stands beside the composer only mid-turn.
fn is_working(screen: &str) -> bool {
    composer(screen).is_some_and(|line| line.contains("ctrl+c"))
}

/// The plan without Cursor's id comment and todo frontmatter.
fn plan_markdown(path: Option<&Path>) -> String {
    let Some(contents) = path.and_then(|path| fs::read_to_string(path).ok()) else { return String::new() };
    let mut text = contents.as_str();
    if text.starts_with("<!--") {
        text = text.split_once("-->").map_or(text, |(_, rest)| rest).trim();
    }
    if let Some(frontmatter) = text.strip_prefix("---") {
        text = frontmatter.split_once("\n---").map_or(text, |(_, rest)| rest);
    }
    text.trim().into()
}

fn approval(question: &str, subject: &str, can_always_allow: bool) -> Permission {
    let (tool, summary) = if subject.starts_with('$') {
        let command = subject.trim_start_matches(['$', ' ']);
        // `$ npm test in .`: the trailing directory is Cursor's.
        let directory = command.rfind(" in ").filter(|at| command[at + 4..].starts_with(['/', '~', '.']));
        ("Shell", directory.map_or(command, |at| &command[..at]))
    } else if let Some((_, url)) = subject.split_once("Web Fetch: ") {
        ("WebFetch", url)
    } else {
        (question.trim_end_matches('?'), subject)
    };
    Permission {
        tool: tool.into(),
        summary: if summary.is_empty() { question } else { summary }.into(),
        allows_always_allow: Some(can_always_allow),
        allows_deny_and_stop: Some(true),
        ..Permission::default()
    }
}

impl Cursor {
    pub fn new(ctx: Arc<Ctx>) -> Self {
        let followups = format!("{}{CURSOR_FOLLOWUP_SUFFIX}", event_file_path(&ctx.id, &ctx.support).display()).into();
        Self { ctx, followups, open: Mutex::default() }
    }

    fn newest_plan(&self) -> Option<PathBuf> {
        let files = fs::read_dir(self.ctx.home.join(".cursor/plans")).ok()?;
        files
            .filter_map(|file| Some(file.ok()?.path()))
            .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
            .max_by_key(|path| fs::metadata(path).and_then(|metadata| metadata.modified()).ok())
    }

    fn card(&self, dialog: &CursorDialog) -> Option<Card> {
        let kind = match dialog {
            CursorDialog::Typing => return None,
            CursorDialog::Approval { question, subject, can_always_allow } => {
                Kind::Permission { request: approval(question, subject, *can_always_allow) }
            }
            CursorDialog::Plan { path } => {
                // A path wrapped at a space loses that space on screen.
                let saved = path.as_ref().map(PathBuf::from).filter(|path| path.is_file()).or_else(|| self.newest_plan());
                let markdown = plan_markdown(saved.as_deref());
                Kind::Plan { plan: Plan { title: plan_title(&markdown), markdown } }
            }
        };
        Some(Card::new(kind, None))
    }

    /// One missed capture shouldn't fail an action a person is waiting on.
    fn screen(&self) -> Option<String> {
        (0..3).find_map(|attempt| {
            if attempt > 0 {
                sleep(Duration::from_millis(200));
            }
            self.ctx.screen()
        })
    }

    fn wait_for(&self, matches: impl Fn(&str) -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            if self.ctx.screen().is_some_and(|screen| matches(&screen)) {
                return true;
            }
            sleep(Duration::from_millis(100));
        }
        false
    }

    /// Queued prompts only go out on a completed `stop`. After a turn that
    /// ended another way they are typed in, once the pane is idle.
    fn deliver_stranded(&self, screen: &str) -> Result<(), String> {
        if !self.followups.exists() || is_working(screen) || dialog(screen).is_some() || draft(screen).is_some() {
            return Ok(());
        }
        let taken = self.followups.with_extension("delivering");
        // The hook moves the queue too; whoever renames it first owns it.
        if fs::rename(&self.followups, &taken).is_err() {
            return Ok(());
        }
        let text = fs::read_to_string(&taken).unwrap_or_default();
        let _ = fs::remove_file(&taken);
        if text.trim().is_empty() { Ok(()) } else { self.ctx.deliver(text.trim()) }
    }

    /// Ctrl-C interrupts a turn, but arms "again to exit" on an idle composer.
    /// In a dialog it only rejects the call, so a second one follows.
    fn interrupt(&self, screen: &str) -> Result<(), String> {
        *self.open.lock().unwrap() = None;
        if dialog(screen).is_some() {
            self.ctx.send(b"\x03")?;
            if !self.wait_for(|screen| dialog(screen).is_none() && is_working(screen)) {
                return Ok(());
            }
        }
        self.ctx.send(b"\x03")?;
        sleep(Duration::from_millis(800));
        // The interrupted prompt returns to the composer, where it would block
        // the next one. One key per write: Cursor drops bursts.
        for _ in 0..40 {
            match self.ctx.screen() {
                Some(screen) if dialog(&screen).is_none() && draft(&screen).is_some() => {}
                _ => break,
            }
            for key in [b"\x15", b"\x7f"] {
                self.ctx.send(key)?;
                sleep(Duration::from_millis(120));
            }
        }
        Ok(())
    }

    /// `n` skips. Shell commands then ask what to do instead; a web fetch skips
    /// at once, so its note follows as a prompt.
    fn skip(&self, note: &str) -> Result<(), String> {
        self.ctx.send(b"n")?;
        let asks = self.wait_for(|screen| screen.contains("Tell the agent what to do instead"));
        match note.trim() {
            "" if asks => self.ctx.send(b"\r"),
            "" => Ok(()),
            note => self.ctx.deliver(note),
        }
    }
}

impl Adapter for Cursor {
    fn refresh(&self) -> Result<(), String> {
        let Some(screen) = self.ctx.screen() else { return Ok(()) };
        self.deliver_stranded(&screen)?;
        let dialog = dialog(&screen);
        let mut open = self.open.lock().unwrap();
        if dialog.is_none() || dialog.as_ref() != open.as_ref().map(|(dialog, _)| dialog) {
            *open = dialog.and_then(|dialog| Some((dialog.clone(), self.card(&dialog)?)));
        }
        Ok(())
    }

    fn prompt(&self, text: &str) -> Result<(), String> {
        if let Some(screen) = self.screen() {
            if dialog(&screen).is_some() {
                return Err(TERMINAL_DIALOG_OPEN.into());
            }
            if is_working(&screen) {
                let queued = fs::read_to_string(&self.followups).unwrap_or_default();
                let queued = if queued.is_empty() { text.into() } else { format!("{queued}\n\n{text}") };
                let temporary = self.followups.with_extension("writing");
                return fs::write(&temporary, queued)
                    .and_then(|()| fs::rename(&temporary, &self.followups))
                    .map_err(|error| error.to_string());
            }
            if draft(&screen).is_some() {
                return Err("Send or clear the unsent text in the terminal first.".into());
            }
        }
        self.ctx.deliver(text)
    }

    fn stop(&self) -> Result<(), String> {
        match self.screen() {
            Some(screen) if is_working(&screen) || dialog(&screen).is_some() => self.interrupt(&screen),
            _ => Ok(()),
        }
    }

    fn answer(&self, card: &str, answer: &Answer) -> Result<Outcome, String> {
        let screen = self.screen().ok_or("The provider connection is unavailable.")?;
        // Checked right before typing: once answered at the computer, these
        // keys would land in the composer.
        let open = {
            let mut open = self.open.lock().unwrap();
            match &*open {
                Some((shown, own)) if own.id.eq_ignore_ascii_case(card) && dialog(&screen).as_ref() == Some(shown) => open.take(),
                _ => None,
            }
        };
        let Some((dialog, _)) = open else { return Ok(Outcome::AlreadyAnswered) };
        match (dialog, answer) {
            (CursorDialog::Approval { .. }, Answer::Allow {}) => self.ctx.send(b"y")?,
            (CursorDialog::Approval { .. }, Answer::AllowWithNote { note }) => {
                self.ctx.send(b"y")?;
                if !note.is_empty() {
                    self.ctx.deliver(note)?;
                }
            }
            (CursorDialog::Approval { can_always_allow: true, .. }, Answer::AlwaysAllow {}) => self.ctx.send(b"\t")?,
            (CursorDialog::Approval { .. }, Answer::Deny {}) => self.skip("")?,
            (CursorDialog::Approval { .. }, Answer::DenyWithNote { note }) => self.skip(note)?,
            (CursorDialog::Approval { .. }, Answer::DenyAndStop {}) => self.interrupt(&screen)?,
            (CursorDialog::Plan { .. }, Answer::ApprovePlan { .. }) => self.ctx.send(b"b")?,
            (CursorDialog::Plan { .. }, Answer::RevisePlan { note }) => {
                self.ctx.send(b"p")?;
                if !self.wait_for(|screen| screen.contains("Describe how to revise the plan")) {
                    return Err("Cursor didn't open the revision prompt.".into());
                }
                self.ctx.deliver(note)?;
            }
            _ => return Err("This dialog doesn't offer that action.".into()),
        }
        Ok(Outcome::Accepted)
    }

    fn pending(&self) -> Vec<Card> {
        self.open.lock().unwrap().iter().map(|(_, card)| card.clone()).collect()
    }

    fn live(&self) -> Transcript {
        Transcript::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_composer_and_approvals_read_like_the_mac() {
        assert_eq!(draft("  → Add a follow-up      ctrl+c to stop"), None);
        assert!(is_working("  → Add a follow-up      ctrl+c to stop"));
        assert_eq!(draft("→ old\n  → half a thought "), Some("half a thought"));
        let shell = approval("Run this command?", "$  npm test in .", true);
        assert_eq!((shell.tool.as_str(), shell.summary.as_str()), ("Shell", "npm test"));
        assert_eq!(approval("Run?", "$ grep x in y", true).summary, "grep x in y");
        assert_eq!(approval("Fetch?", "Web Fetch: https://a.b", false).tool, "WebFetch");
    }
}
