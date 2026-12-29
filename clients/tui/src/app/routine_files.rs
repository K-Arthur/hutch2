//! The Routines screen's routine-file rows: turning one on or off and running
//! it once. The daemon decides; the row changes only when `/v1/routines`
//! says it did.

use serde_json::Value;

use crate::api_work::change_key;
use crate::app::App;
use crate::events::WorkerCommand;
use crate::model::Problem;
use crate::work::Overlay;
use crate::work::routines::{RoutineFile, RoutineView, file_id, history_lines};

impl App {
    /// `f` on the Routines screen: All → On → Failing → Needs you → Paused.
    pub fn cycle_routines_filter(&mut self) {
        self.work.routines_filter = self.work.routines_filter.next();
        self.work.routines_selected = 0;
        self.refresh_routines_view();
        self.dirty = true;
    }
    pub(crate) fn apply_routine_files(&mut self, result: Result<Vec<RoutineFile>, Problem>) {
        match result {
            Ok(files) => {
                self.work.routine_files = files;
                self.refresh_routines_view();
            }
            Err(problem) => self.set_notice(format!("routines unavailable: {}", problem.text())),
        }
        self.dirty = true;
    }

    pub(crate) fn apply_routine_changed(
        &mut self,
        id: &str,
        verb: &str,
        result: Result<Value, Problem>,
    ) {
        match result {
            Ok(body) if body.get("replayed").and_then(Value::as_bool) == Some(true) => {
                self.set_notice(format!("{id}: already done, nothing new was started"));
            }
            Ok(body) => self.set_notice(done_notice(id, verb, &body)),
            Err(problem) => {
                self.set_notice(format!("could not {verb} {id}: {}", problem.text()));
            }
        }
        self.dirty = true;
    }

    /// Space on a routine-file row: asks the daemon to flip `enabled`.
    pub(crate) fn toggle_routine_file(&mut self, row: &RoutineView) {
        let Some(id) = file_id(row).map(str::to_string) else {
            return;
        };
        let enabled = row.paused;
        let verb = if enabled { "turning on" } else { "turning off" };
        self.send_routine_command(
            WorkerCommand::SetRoutineEnabled {
                key: change_key("routine-enabled", &id),
                id: id.clone(),
                enabled,
            },
            format!("{verb} {id}"),
        );
    }

    /// `r` on the Routines screen: one run now, for routine-file rows only.
    pub fn run_selected_routine(&mut self) {
        let Some(row) = self.work.routines.get(self.work.routines_selected).cloned() else {
            self.set_notice("no routine selected");
            return;
        };
        let Some(id) = file_id(&row).map(str::to_string) else {
            self.set_notice(format!(
                "{} runs on the assistant's schedule; open the assistant to change it",
                row.title
            ));
            return;
        };
        self.send_routine_command(
            WorkerCommand::RunRoutineNow {
                key: change_key("routine-run", &id),
                id: id.clone(),
            },
            format!("starting one run of {id}"),
        );
    }

    /// `h` on the Routines screen: the selected routine file's firings.
    pub fn open_routine_history(&mut self) {
        let Some(row) = self.work.routines.get(self.work.routines_selected).cloned() else {
            self.set_notice("no routine selected");
            return;
        };
        let Some(id) = file_id(&row).map(str::to_string) else {
            self.set_notice("this row's last firing is shown above; enter opens its run");
            return;
        };
        self.send_routine_command(
            WorkerCommand::FetchRoutineHistory { id: id.clone() },
            format!("reading the history of {id}"),
        );
    }

    pub(crate) fn apply_routine_history(&mut self, id: &str, result: Result<Value, Problem>) {
        match result {
            Ok(firings) => {
                let name = self
                    .work
                    .routine_files
                    .iter()
                    .find(|file| file.id == id)
                    .map(|file| file.name.clone())
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| id.to_string());
                self.notice = None;
                self.overlay = Overlay::Source {
                    title: format!("History · {name}"),
                    lines: history_lines(&firings),
                    scroll: 0,
                };
            }
            Err(problem) => {
                self.set_notice(format!("history of {id} unavailable: {}", problem.text()));
            }
        }
        self.dirty = true;
    }

    fn send_routine_command(&mut self, command: WorkerCommand, notice: String) {
        match &self.worker_tx {
            Some(tx) if tx.send(command).is_ok() => self.set_notice(notice),
            _ => self.set_notice("daemon worker is not running; nothing changed"),
        }
        self.dirty = true;
    }
}

fn done_notice(id: &str, verb: &str, body: &Value) -> String {
    match verb {
        "run" => match body.get("run_id").and_then(Value::as_str) {
            Some(run_id) => format!("{id}: run {run_id} started"),
            None => format!("{id}: run requested"),
        },
        "turn on" => format!("{id} is on"),
        "turn off" => format!("{id} is off; it will not fire until you turn it on"),
        other => format!("{id}: {other} done"),
    }
}
