//! The core's public shape: commands in, ordered events out.
//!
//! One worker thread owns all state, so commands apply in the order they were
//! sent and events leave in the order they happened. UIs never touch state
//! directly; they send a `Command` and react to `Event`s on their own thread.

use crate::domain::{SessionStatus, can_transition};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Command {
    Transition { session_id: String, to: SessionStatus },
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Event {
    StatusChanged { session_id: String, from: Option<SessionStatus>, to: SessionStatus },
    TransitionRefused { session_id: String, from: Option<SessionStatus>, to: SessionStatus },
}

/// Implemented by each UI. Called on the core's worker thread; implementations
/// hand the event to their own UI thread and return quickly.
#[cfg_attr(feature = "ffi", uniffi::export(with_foreign))]
pub trait EventSink: Send + Sync {
    fn on_event(&self, event: Event);
}

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct Core {
    // ponytail: unbounded channel; bound it once a producer (PTY, hooks) can outrun the worker.
    commands: Mutex<Option<mpsc::Sender<Command>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl Core {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn new(sink: Arc<dyn EventSink>) -> Arc<Self> {
        let (tx, rx) = mpsc::channel::<Command>();
        let worker = std::thread::Builder::new()
            .name("flotilla-core".into())
            .spawn(move || {
                let mut statuses: HashMap<String, SessionStatus> = HashMap::new();
                for command in rx {
                    sink.on_event(apply(&mut statuses, command));
                }
            })
            .expect("spawn core worker");
        Arc::new(Self { commands: Mutex::new(Some(tx)), worker: Mutex::new(Some(worker)) })
    }

    /// Queues a command. Returns false once the core has shut down.
    pub fn send(&self, command: Command) -> bool {
        match &*self.commands.lock().unwrap() {
            Some(tx) => tx.send(command).is_ok(),
            None => false,
        }
    }

    /// Stops accepting commands, drains the queue, and waits for the worker.
    pub fn shutdown(&self) {
        self.commands.lock().unwrap().take();
        if let Some(worker) = self.worker.lock().unwrap().take() {
            // Called from inside `on_event` (the worker itself): joining would deadlock.
            if worker.thread().id() != std::thread::current().id() {
                let _ = worker.join();
            }
        }
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn apply(statuses: &mut HashMap<String, SessionStatus>, command: Command) -> Event {
    match command {
        Command::Transition { session_id, to } => {
            let from = statuses.get(&session_id).copied();
            if can_transition(from, to) {
                statuses.insert(session_id.clone(), to);
                Event::StatusChanged { session_id, from, to }
            } else {
                Event::TransitionRefused { session_id, from, to }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SessionStatus::*;

    struct Collect(Mutex<Vec<Event>>);
    impl EventSink for Collect {
        fn on_event(&self, event: Event) {
            self.0.lock().unwrap().push(event);
        }
    }

    #[test]
    fn commands_apply_in_order_and_shutdown_drains() {
        let sink = Arc::new(Collect(Mutex::new(vec![])));
        let core = Core::new(sink.clone());
        let t = |to| Command::Transition { session_id: "a".into(), to };
        for to in [Working, Crashed, ReadyForReview, Working] {
            assert!(core.send(t(to)));
        }
        core.shutdown();
        assert!(!core.send(t(Working)));
        let id = || "a".to_string();
        assert_eq!(
            *sink.0.lock().unwrap(),
            vec![
                Event::StatusChanged { session_id: id(), from: None, to: Working },
                Event::StatusChanged { session_id: id(), from: Some(Working), to: Crashed },
                Event::TransitionRefused { session_id: id(), from: Some(Crashed), to: ReadyForReview },
                Event::StatusChanged { session_id: id(), from: Some(Crashed), to: Working },
            ]
        );
    }
}
