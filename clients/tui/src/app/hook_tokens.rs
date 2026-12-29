//! Webhook tokens from the Routines screen. A token is shown once, in an
//! overlay, and lives nowhere else in the terminal: not in the notice, not in
//! state after the overlay closes, not in any log.

use serde_json::Value;

use crate::api_work::change_key;
use crate::app::App;
use crate::events::WorkerCommand;
use crate::model::Problem;
use crate::work::Overlay;
use crate::work::routines::{HookView, hooks};

impl App {
    pub(crate) fn apply_hooks(&mut self, result: Result<Vec<HookView>, Problem>) {
        match result {
            Ok(list) => self.work.hooks = Some(list),
            Err(problem) => self.set_notice(format!("webhooks unavailable: {}", problem.text())),
        }
        self.dirty = true;
    }

    /// `w` makes a token, or replaces one after a second press; `x` removes
    /// one after a second press. Any other key cancels a pending second press.
    pub fn hook_token_key(&mut self, pressed: char) {
        let Some(row) = self.work.routines.get(self.work.routines_selected).cloned() else {
            return;
        };
        let Some(path) = row.hook_path.clone() else {
            self.work.hook_confirm = None;
            self.set_notice("this row is not a webhook trigger; nothing changed");
            return;
        };
        let has_token = self
            .work
            .hooks
            .as_deref()
            .and_then(|list| hooks::find(list, &row.bot_id, &path))
            .is_some_and(|hook| hook.token_set);
        let needs_second = pressed == 'x' || has_token;
        let armed = self.work.hook_confirm.as_ref() == Some(&(row.id.clone(), pressed));
        if needs_second && !armed {
            self.work.hook_confirm = Some((row.id.clone(), pressed));
            self.set_notice(second_press_notice(pressed, &path));
            return;
        }
        self.work.hook_confirm = None;
        let command = if pressed == 'x' {
            WorkerCommand::RevokeHookToken {
                bot_id: row.bot_id.clone(),
                path: path.clone(),
            }
        } else {
            WorkerCommand::IssueHookToken {
                key: change_key("hook-token", &row.bot_id),
                bot_id: row.bot_id.clone(),
                path: path.clone(),
            }
        };
        match &self.worker_tx {
            Some(tx) if tx.send(command).is_ok() => {
                self.set_notice(format!("asking the daemon about {path}"))
            }
            _ => self.set_notice("daemon worker is not running; nothing changed"),
        }
    }

    pub(crate) fn apply_hook_token_issued(&mut self, result: Result<Value, Problem>) {
        match result {
            Ok(body) => match body.get("token").and_then(Value::as_str) {
                Some(token) => {
                    self.notice = None;
                    self.overlay = Overlay::Source {
                        title: "Webhook token · shown once".to_string(),
                        lines: token_lines(&body, token),
                        scroll: 0,
                    };
                }
                None => self.set_notice(
                    "already made with this request; the token is not shown again, press w to replace it",
                ),
            },
            Err(problem) => self.set_notice(format!("could not make a token: {}", problem.text())),
        }
        self.dirty = true;
    }

    pub(crate) fn apply_hook_token_revoked(&mut self, result: Result<Value, Problem>) {
        match result {
            Ok(body) if body.get("revoked").and_then(Value::as_bool) == Some(true) => {
                self.set_notice("token removed; calls with it are refused from now on")
            }
            Ok(_) => self.set_notice("there was no token to remove"),
            Err(problem) => {
                self.set_notice(format!("could not remove the token: {}", problem.text()))
            }
        }
        self.dirty = true;
    }
}

fn second_press_notice(pressed: char, path: &str) -> String {
    if pressed == 'x' {
        format!("press x again to remove the token for {path}; callers using it will be refused")
    } else {
        format!("press w again to replace the token for {path}; the old one stops working")
    }
}

fn token_lines(body: &Value, token: &str) -> Vec<String> {
    let header = body
        .get("header")
        .and_then(Value::as_str)
        .unwrap_or("X-Hutch-Hook-Token");
    let inbound = body
        .get("inbound_path")
        .and_then(Value::as_str)
        .unwrap_or("");
    vec![
        "Copy this token now. Hutch keeps only a digest of it; it is not shown again.".to_string(),
        String::new(),
        format!("{header}: {token}"),
        String::new(),
        format!("Callers send it as that header to POST {inbound} on this computer's daemon,"),
        "with an Idempotency-Key header for each delivery. A token in the URL is refused."
            .to_string(),
        String::new(),
        "Esc closes this and the terminal forgets the token.".to_string(),
    ]
}
