use crate::api_work;
use crate::app::App;
use crate::events::WorkerCommand;
use crate::work::settings;
use crate::work::state::CapsEdit;

const SETTINGS_ROWS: usize = 11;

impl App {
    pub fn settings_row_count(&self) -> usize {
        SETTINGS_ROWS
    }

    pub fn settings_toggle_batch(&mut self) {
        let current = self
            .work
            .settings_batch_pending
            .unwrap_or(self.work.batch_setting);
        self.work.settings_batch_pending = Some(!current);
    }

    pub fn settings_save_batch(&mut self) {
        let Some(value) = self.work.settings_batch_pending else {
            self.set_notice("no batching change to save");
            return;
        };
        match settings::save_batch_setting(&self.app_data, value) {
            Ok(path) => {
                self.work.settings_batch_pending = None;
                self.refresh_batch_setting();
                let word = if value { "on" } else { "off" };
                self.set_notice(format!(
                    "saved: approvals batching {word} · {}",
                    path.display()
                ));
            }
            Err(error) => self.set_notice(format!("save failed: {error}")),
        }
    }

    pub fn settings_start_caps_edit(&mut self) {
        let Some(caps) = self.caps.as_ref() else {
            self.set_notice("caps have not been read from the channel yet");
            return;
        };
        if !caps.available {
            self.set_notice(format!(
                "caps unavailable: {}",
                caps.unavailable_reason
                    .as_deref()
                    .unwrap_or("the policy store could not be read")
            ));
            return;
        }
        self.work.settings_caps_edit = Some(CapsEdit {
            per_run: option_number(caps.caps.per_run_usd),
            per_day: option_number(caps.caps.per_day_usd),
            field: 0,
            error: None,
        });
    }

    pub fn settings_submit_caps(&mut self, edit: CapsEdit) {
        let per_run = match parse_cap_bound(&edit.per_run) {
            Ok(value) => value,
            Err(message) => {
                self.settings_caps_error(edit, message);
                return;
            }
        };
        let per_day = match parse_cap_bound(&edit.per_day) {
            Ok(value) => value,
            Err(message) => {
                self.settings_caps_error(edit, message);
                return;
            }
        };
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        let body = settings::caps_body(self.caps.as_ref(), per_run, per_day);
        let key = api_work::change_key("caps", "policy");
        let _ = tx.send(WorkerCommand::UpdateCaps { caps: body, key });
        self.work.settings_caps_edit = None;
        self.set_notice("saving policy caps");
    }

    fn settings_caps_error(&mut self, mut edit: CapsEdit, message: String) {
        edit.error = Some(message);
        self.work.settings_caps_edit = Some(edit);
        self.dirty = true;
    }
}

fn option_number(value: Option<f64>) -> String {
    value.map(|number| number.to_string()).unwrap_or_default()
}

fn parse_cap_bound(text: &str) -> Result<Option<f64>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let value = trimmed
        .parse::<f64>()
        .map_err(|_| format!("{trimmed} is not a number"))?;
    if !value.is_finite() || value < 0.0 {
        return Err("caps must be finite and zero or greater".to_string());
    }
    Ok(Some(value))
}
