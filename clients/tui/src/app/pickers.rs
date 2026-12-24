use crate::app::{App, Overlay};
use crate::events::WorkerCommand;
use crate::work::models::ModelChoice;

pub const POSTURES: [(&str, &str); 3] = [
    ("Ask", "everything parks for your decision"),
    ("Reads free", "reads run · writes and sends park"),
    ("Reads and writes free", "deletes and sends still park"),
];

impl App {
    pub fn open_model_picker(&mut self, for_next_run: bool) {
        self.refresh_models();
        let selected = self
            .work
            .models
            .as_ref()
            .and_then(|view| view.choices.iter().position(|c| c.current))
            .unwrap_or(0);
        self.overlay = Overlay::ModelPicker {
            filter: String::new(),
            selected,
            for_next_run,
        };
        self.dirty = true;
    }

    pub fn open_private_model_picker(&mut self) {
        self.refresh_models();
        let selected = self
            .work
            .models
            .as_ref()
            .and_then(|view| {
                let current = self.private.model.as_ref()?;
                view.choices
                    .iter()
                    .position(|c| c.id == current.model && c.provider == current.provider)
            })
            .unwrap_or(0);
        self.overlay = Overlay::PrivateModelPicker {
            filter: String::new(),
            selected,
        };
        self.dirty = true;
    }

    pub fn private_model_choices(&self, filter: &str) -> Vec<crate::work::models::ModelChoice> {
        self.picker_model_choices(filter)
    }

    pub fn select_private_model(&mut self, choice: crate::work::models::ModelChoice) {
        if let Some(error) = self.private_model_write_block() {
            self.set_notice(error);
            return;
        }
        self.private.loading_model = true;
        self.private.model_error = None;
        let bot_id = self.main_bot_id();
        if let Some(tx) = &self.worker_tx {
            let _ = tx.send(WorkerCommand::FetchPrivateModel {
                bot_id,
                provider: Some(choice.provider.clone()),
                model: Some(choice.id.clone()),
            });
            self.set_notice(format!(
                "private model preview: {}/{}",
                choice.provider, choice.id
            ));
        } else {
            self.private.loading_model = false;
            self.private.model_error = Some("Channel is not connected".to_string());
        }
        self.dirty = true;
    }

    fn private_model_write_block(&self) -> Option<String> {
        if self.private.active_run().is_some() || self.private.sending {
            return Some(
                "a private run is active; wait for it to finish before changing models".to_string(),
            );
        }
        None
    }

    pub fn open_posture_switcher(&mut self) {
        self.overlay = Overlay::PostureSwitcher { selected: 0 };
        self.dirty = true;
    }

    pub fn picker_model_choices(&self, filter: &str) -> Vec<ModelChoice> {
        let Some(view) = &self.work.models else {
            return Vec::new();
        };
        let needle = filter.trim().to_ascii_lowercase();
        view.choices
            .iter()
            .filter(|choice| {
                needle.is_empty()
                    || choice.id.to_ascii_lowercase().contains(&needle)
                    || choice.provider.to_ascii_lowercase().contains(&needle)
                    || choice.provider_label.to_ascii_lowercase().contains(&needle)
                    || choice.tier.to_ascii_lowercase().contains(&needle)
            })
            .cloned()
            .collect()
    }

    pub fn select_model_for_next_run(&mut self) {
        let choice = self
            .work
            .models
            .as_ref()
            .and_then(|view| view.selected(self.work.models_selected).cloned());
        if let Some(choice) = choice {
            self.apply_next_run_choice(choice);
        } else {
            self.set_notice("no model is listed from live metadata");
        }
    }

    pub fn apply_picker_model(&mut self, choice: ModelChoice, for_next_run: bool) {
        if for_next_run {
            self.apply_next_run_choice(choice);
            return;
        }
        if let Some(idx) = self.work.models.as_ref().and_then(|view| {
            view.choices
                .iter()
                .position(|c| c.id == choice.id && c.provider == choice.provider)
        }) {
            self.work.models_selected = idx;
            self.dispatch_model_select();
        }
    }

    fn apply_next_run_choice(&mut self, choice: ModelChoice) {
        if let Some(reason) = self.model_write_block() {
            self.set_notice(reason);
            return;
        }
        if self.worker_tx.is_none() {
            self.set_notice("channel offline — cannot update model");
            return;
        }
        self.work.t6.pending_next_run_model = Some((choice.provider.clone(), choice.id.clone()));
        if let Some(idx) = self.work.models.as_ref().and_then(|view| {
            view.choices
                .iter()
                .position(|c| c.id == choice.id && c.provider == choice.provider)
        }) {
            self.work.models_selected = idx;
        }
        self.dispatch_model_select();
    }

    pub fn apply_posture_choice(&mut self, index: usize) {
        self.overlay = Overlay::None;
        match index {
            0 => self.set_notice("posture: Ask · everything parks for your decision"),
            1 | 2 => self.set_notice(
                "read-only posture presets need a daemon policy route; use standing rules in Activity (ctrl+g 2) to auto-allow reads or writes",
            ),
            _ => {}
        }
    }
}
