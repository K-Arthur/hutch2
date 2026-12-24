use crate::api_work;
use crate::app::{App, Focus, Overlay, Screen};
use crate::events::WorkerCommand;
use crate::model::{BotView, Problem};
use crate::work::models::load_models;

impl App {
    pub fn open_models(&mut self) {
        if matches!(self.screen, Screen::Start | Screen::FirstRun | Screen::Chat) {
            self.work.return_screen = self.screen;
        }
        self.screen = Screen::Models;
        self.overlay = Overlay::None;
        self.notice = None;
        self.focus = Focus::Composer;
        self.refresh_models();
        self.dirty = true;
    }

    pub fn refresh_models(&mut self) {
        let bot_id = self.active_bot_id.clone();
        let fallback = self.model_bot().and_then(|bot| bot.model.clone());
        let view = load_models(&self.app_data, &bot_id, fallback.as_ref());
        let current = view.choices.iter().position(|choice| choice.current);
        let max_index = view.choices.len().saturating_sub(1);
        self.work.models_selected = current
            .unwrap_or_else(|| self.work.models_selected.min(max_index))
            .min(max_index);
        self.work.models_persistent = view.current_persistent;
        self.work.models = Some(view);
    }

    pub fn model_bot(&self) -> Option<BotView> {
        self.bot_by_id(&self.active_bot_id).cloned()
    }

    pub fn model_write_block(&self) -> Option<String> {
        let Some(bot) = self.model_bot() else {
            return Some("blocked: no bot is selected".to_string());
        };
        if !bot.configured {
            return Some(format!(
                "blocked: model selection needs a configured bot; {} is implicit and PATCH /v1/bots/{} has no target",
                bot.name, bot.id
            ));
        }
        None
    }

    pub fn dispatch_model_select(&mut self) {
        let choice = self
            .work
            .models
            .as_ref()
            .and_then(|view| view.selected(self.work.models_selected).cloned());
        let Some(choice) = choice else {
            self.set_notice("no model is listed from live metadata");
            return;
        };
        if let Some(reason) = self.model_write_block() {
            self.set_notice(reason);
            return;
        }
        let Some(bot) = self.model_bot() else {
            return;
        };
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        let key = api_work::change_key("model", &bot.id);
        let persistent = choice.persistent && self.work.models_persistent;
        let _ = tx.send(WorkerCommand::UpdateBotModel {
            bot_id: bot.id.clone(),
            provider: choice.provider.clone(),
            model: choice.id.clone(),
            persistent,
            key,
        });
        self.set_notice(format!(
            "selecting {} · {}{} · applies from next run",
            choice.id,
            choice.provider,
            if persistent { " · Persistent" } else { "" }
        ));
    }

    pub(crate) fn apply_bot_model_updated(&mut self, result: Result<BotView, Problem>) {
        match result {
            Ok(bot) => {
                if self.main_bot.as_ref().is_some_and(|main| main.id == bot.id) {
                    self.main_bot = Some(bot.clone());
                }
                if let Some(existing) = self.bots.iter_mut().find(|item| item.id == bot.id) {
                    *existing = bot.clone();
                } else {
                    self.bots.push(bot.clone());
                }
                self.refresh_models();
                let provider = bot
                    .model
                    .as_ref()
                    .and_then(|model| model.provider.clone())
                    .unwrap_or_else(|| "unknown provider".to_string());
                let model = bot
                    .model
                    .as_ref()
                    .and_then(|model| model.model.clone())
                    .unwrap_or_else(|| "unknown model".to_string());
                self.set_notice(format!(
                    "model set to {model} · {provider} · applies from next run"
                ));
            }
            Err(problem) => self.set_notice(format!("model selection failed: {}", problem.text())),
        }
        self.dirty = true;
    }
}
