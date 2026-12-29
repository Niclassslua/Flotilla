//! How the phone controls each agent. Pi has no adapter on either platform.

mod antigravity;
mod claude;
mod codex;
mod cursor;
mod opencode;
mod rpc;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use flotilla_core::domain::AgentKind;
use flotilla_core::runtime::tmux::{TmuxConfig, tmux_capture_pane, tmux_send_bytes, tmux_session_name};
use flotilla_core::session::companion::RuntimeDescriptor;
use flotilla_core::store::CoreSessionRecord;

use crate::bridge::Bridge;
use crate::model::{Answer, Card, Outcome};
use crate::transcript::Transcript;

pub const DIALOG_OPEN: &str = "Answer the open dialog first.";
const TERMINAL_DIALOG_OPEN: &str = "Answer the terminal dialog first.";
const WRONG_ANSWER: &str = "That answer doesn't match this request.";

/// Calls for one session never overlap, except `pending`, `live` and
/// `suppresses_fallback`, which must not block on the agent.
pub trait Adapter: Send + Sync {
    fn refresh(&self) -> Result<(), String>;
    fn prompt(&self, text: &str) -> Result<(), String>;
    fn stop(&self) -> Result<(), String>;
    fn answer(&self, card: &str, answer: &Answer) -> Result<Outcome, String>;
    fn pending(&self) -> Vec<Card>;
    /// Live text, retries and failures. OpenCode's whole conversation too.
    fn live(&self) -> Transcript;
    fn suppresses_fallback(&self) -> bool {
        false
    }
    fn close(&self) {}
}

pub type Deliver = Arc<dyn Fn(&str, &str) -> Result<(), String> + Send + Sync>;
pub type OnChange = Arc<dyn Fn() + Send + Sync>;

/// What every adapter needs to reach its session.
pub struct Ctx {
    pub id: String,
    pub support: PathBuf,
    pub home: PathBuf,
    pub tmux: TmuxConfig,
    pub tmux_executable: String,
    pub session: Mutex<CoreSessionRecord>,
    /// Submits a prompt through the core, which knows the agent's composer.
    pub deliver: Deliver,
    pub bridge: Arc<Bridge>,
    pub on_change: OnChange,
}

impl Ctx {
    fn session(&self) -> CoreSessionRecord {
        self.session.lock().unwrap().clone()
    }

    fn screen(&self) -> Option<String> {
        tmux_capture_pane(self.tmux_executable.clone(), self.tmux.clone(), tmux_session_name(self.id.clone()))
    }

    pub fn send(&self, bytes: &[u8]) -> Result<(), String> {
        tmux_send_bytes(&self.tmux_executable, &self.tmux, &tmux_session_name(self.id.clone()), bytes)
            .map_err(|_| "The agent isn't running.".into())
    }

    fn deliver(&self, text: &str) -> Result<(), String> {
        (self.deliver)(&self.id, text)
    }
}

fn pasted(text: &str) -> String {
    // The end marker inside a prompt would let the rest be read as keys.
    format!("\x1b[200~{}\x1b[201~", text.replace("\x1b[201~", ""))
}

pub fn make(ctx: Arc<Ctx>) -> Option<Arc<dyn Adapter>> {
    let agent = ctx.session().agent;
    let descriptor = RuntimeDescriptor::read(&ctx.id, &ctx.support).filter(|descriptor| descriptor.agent == agent);
    Some(match agent {
        AgentKind::ClaudeCode => Arc::new(claude::Claude::new(ctx)),
        AgentKind::CursorAgent => Arc::new(cursor::Cursor::new(ctx)),
        AgentKind::CodexCli => codex::Codex::new(ctx, descriptor?.endpoint),
        AgentKind::OpenCode => opencode::OpenCode::new(ctx, descriptor?),
        AgentKind::Antigravity => Arc::new(antigravity::Antigravity::new(ctx, descriptor?.endpoint)),
        AgentKind::Pi => return None,
    })
}
