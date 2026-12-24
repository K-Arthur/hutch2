use crate::app::{App, Overlay};
use crate::events::WorkerCommand;

pub const ENGINE_ACTIONS: [(&str, &str); 4] = [
    ("start", "start the engine when it is stopped or crashed"),
    ("stop", "stop the engine; chats and rules stay on disk"),
    (
        "restart",
        "stop then start; also clears an unreachable engine",
    ),
    ("refresh", "re-read /v1/daemon/status and the log path"),
];

impl App {
    pub fn open_engine_overlay(&mut self) {
        self.overlay = Overlay::Engine { selected: 0 };
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::RefreshStatus);
        }
        self.dirty = true;
    }

    /// Which actions the overlay offers. The daemon refuses a start while the
    /// supervisor believes the engine is ready, starting or restarting, even if
    /// its process is gone (`unreachable`), and `stop` clears every one of those
    /// states. So a state the person can get stuck in always offers Stop and
    /// Restart, and Start is offered only where the daemon will accept it.
    pub fn engine_action_enabled(&self, index: usize) -> bool {
        let state = self.status.as_ref().map(|status| status.state.as_str());
        match index {
            0 => state.is_none_or(|state| state == "stopped" || state == "crashed"),
            1 | 2 => state.is_some_and(|state| {
                matches!(state, "running" | "starting" | "unreachable" | "crashed")
            }),
            3 => true,
            _ => false,
        }
    }

    pub fn activate_engine_action(&mut self, index: usize) {
        self.overlay = Overlay::Engine { selected: index };
        if !self.engine_action_enabled(index) {
            let word = match index {
                0 => {
                    "start is for a stopped or crashed engine; use Restart on a running or unreachable one"
                }
                1 | 2 => "the engine is already stopped",
                _ => "action unavailable",
            };
            self.set_notice(word);
            return;
        }
        match index {
            0 => self.dispatch_start_daemon(),
            1 => {
                if let Some(tx) = &self.worker_tx {
                    let _ = tx.send(WorkerCommand::StopDaemon);
                    self.set_notice("stopping the engine");
                } else {
                    self.set_notice("Channel is not connected");
                }
            }
            2 => {
                if let Some(tx) = &self.worker_tx {
                    let _ = tx.send(WorkerCommand::RestartDaemon);
                    self.set_notice("restarting the engine");
                } else {
                    self.set_notice("Channel is not connected");
                }
            }
            3 => {
                if let Some(tx) = &self.worker_tx {
                    let _ = tx.send(WorkerCommand::RefreshStatus);
                    self.set_notice("refreshing engine status");
                } else {
                    self.set_notice("Channel is not connected");
                }
            }
            _ => {}
        }
    }
}
