use serde_json::{Value, json};

use crate::api_work;
use crate::app::{App, Focus, Overlay, Screen};
use crate::events::WorkerCommand;
use crate::model::{BotView, Problem};
use crate::work::{BotFieldEdit, BotFieldKind};

pub const RESIDENT_FACES: [(&str, &str); 8] = [
    ("ghost bell", "Ghost Bell"),
    ("gabble hutch", "Gabble Hutch"),
    ("hopper hare", "Hopper Hare"),
    ("lantern dove", "Lantern Dove"),
    ("transceiver pod", "Transceiver Pod"),
    ("bastion keep", "Bastion Keep"),
    ("beacon sprite", "Beacon Sprite"),
    ("mocha chassis", "Mocha Chassis"),
];

pub const BOT_SETTINGS_ROWS: usize = 11;

impl App {
    pub fn open_bot_settings(&mut self, bot_id: &str) {
        self.work.return_screen = if self.screen == Screen::BotSettings {
            self.work.return_screen
        } else {
            self.screen
        };
        self.work.t6.bot_settings_id = Some(bot_id.to_string());
        self.work.t6.bot_settings_selected = 0;
        self.work.t6.bot_settings_edit = None;
        self.overlay = Overlay::None;
        self.notice = None;
        self.screen = Screen::BotSettings;
        self.focus = Focus::Composer;
        self.dirty = true;
    }

    pub fn current_settings_bot(&self) -> Option<&BotView> {
        let id = self
            .work
            .t6
            .bot_settings_id
            .as_deref()
            .unwrap_or(&self.active_bot_id);
        self.bot_by_id(id).or(self.main_bot.as_ref())
    }

    pub fn cycle_bot_face(&mut self) {
        let Some(bot) = self.current_settings_bot().cloned() else {
            return;
        };
        if !bot.configured {
            self.set_notice("blocked: configure or create this bot before editing its face");
            return;
        }
        let next = next_face_key(&bot.face);
        self.dispatch_patch_bot(
            &bot.id,
            json!({ "face": next.0 }),
            &format!("face set to {}", next.1),
        );
    }

    pub fn toggle_bot_zdr(&mut self) {
        let Some(bot) = self.current_settings_bot().cloned() else {
            return;
        };
        if !bot.configured {
            self.set_notice("blocked: configure this bot before editing ZDR");
            return;
        }
        let Some(model) = bot.model.as_ref() else {
            self.set_notice("blocked: pin a model for this bot before toggling ZDR");
            return;
        };
        let next_zdr = !model.zdr;
        let Some(provider) = model.provider.as_deref() else {
            self.set_notice("blocked: bot has no pinned provider for ZDR");
            return;
        };
        let Some(model_id) = model.model.as_deref() else {
            self.set_notice("blocked: bot has no pinned model for ZDR");
            return;
        };
        let patch = json!({
            "model": {
                "sticky": true,
                "provider": provider,
                "model": model_id,
                "zdr": next_zdr,
            }
        });
        let word = if next_zdr { "on" } else { "off" };
        self.dispatch_patch_bot(&bot.id, patch, &format!("ZDR {word}"));
    }

    pub fn begin_bot_field_edit(&mut self, field: BotFieldKind) {
        let Some(bot) = self.current_settings_bot().cloned() else {
            return;
        };
        if !bot.configured {
            self.set_notice("blocked: implicit main bot cannot be edited until configured");
            return;
        }
        let value = match field {
            BotFieldKind::Name => bot.name,
            BotFieldKind::Role => bot.job_description,
            BotFieldKind::Workspace => bot.workspace.unwrap_or_default(),
        };
        self.work.t6.bot_settings_edit = Some(BotFieldEdit {
            field,
            value,
            error: None,
        });
    }

    pub fn submit_bot_field_edit(&mut self, mut edit: BotFieldEdit) {
        let trimmed = edit.value.trim().to_string();
        if trimmed.is_empty() {
            edit.error = Some("value cannot be empty".to_string());
            self.work.t6.bot_settings_edit = Some(edit);
            return;
        }
        let Some(bot) = self.current_settings_bot().cloned() else {
            self.work.t6.bot_settings_edit = None;
            return;
        };
        let (patch, label) = match edit.field {
            BotFieldKind::Name => (json!({ "name": trimmed }), "name updated"),
            BotFieldKind::Role => (json!({ "job_description": trimmed }), "role updated"),
            BotFieldKind::Workspace => (json!({ "workspace": trimmed }), "workspace updated"),
        };
        self.work.t6.bot_settings_edit = None;
        self.dispatch_patch_bot(&bot.id, patch, label);
    }

    pub fn duplicate_settings_bot(&mut self) {
        let Some(bot) = self.current_settings_bot().cloned() else {
            return;
        };
        let name = format!("{} copy", bot.name);
        let role = if bot.job_description.trim().is_empty() {
            "Assistant".to_string()
        } else {
            bot.job_description.clone()
        };
        let face_index = resident_index(&bot.face);
        self.overlay = Overlay::NewBot {
            name,
            role,
            face_index,
            field: 0,
            error: None,
        };
    }

    pub fn open_new_bot_overlay(&mut self) {
        self.overlay = Overlay::NewBot {
            name: String::new(),
            role: String::new(),
            face_index: 0,
            field: 0,
            error: None,
        };
    }

    pub fn submit_new_bot(&mut self, name: String, role: String, face_index: usize) {
        let name_t = name.trim().to_string();
        let role_t = role.trim().to_string();
        if name_t.is_empty() {
            self.overlay = Overlay::NewBot {
                name,
                role,
                face_index,
                field: 0,
                error: Some("name is required".to_string()),
            };
            return;
        }
        let desc = if role_t.is_empty() {
            format!("{name_t} assistant")
        } else {
            role_t
        };
        let id = slug_bot_id(&name_t);
        let face = RESIDENT_FACES
            .get(face_index % RESIDENT_FACES.len())
            .map(|(k, _)| *k)
            .unwrap_or("ghost bell");
        let workspace = self
            .main_bot
            .as_ref()
            .and_then(|b| b.workspace.clone())
            .filter(|w| !w.trim().is_empty())
            .unwrap_or_else(|| ".".to_string());
        let body = json!({
            "id": id,
            "name": name_t,
            "face": face,
            "job_description": desc,
            "persona": format!("You are {name_t}, a helpful Hutch assistant."),
            "tools": ["file.read"],
            "workspace": workspace,
            "schedule": { "kind": "manual" },
        });
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        let key = api_work::change_key("bot-create", &id);
        let _ = tx.send(WorkerCommand::CreateBot { body, key });
        self.overlay = Overlay::None;
        self.set_notice(format!("creating bot {name_t}"));
    }

    pub fn dispatch_patch_bot(&mut self, bot_id: &str, patch: Value, notice: &str) {
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        let key = api_work::change_key("bot-patch", bot_id);
        let _ = tx.send(WorkerCommand::PatchBot {
            bot_id: bot_id.to_string(),
            patch,
            key,
        });
        self.set_notice(notice.to_string());
    }

    pub(crate) fn apply_bot_patched(&mut self, result: Result<BotView, Problem>, ok_notice: &str) {
        match result {
            Ok(updated) => {
                self.upsert_bot_view(updated);
                self.refresh_routines_view();
                if self.screen == Screen::Providers {
                    self.refresh_providers_view();
                }
                self.set_notice(ok_notice.to_string());
            }
            Err(problem) => self.set_notice(format!("bot update failed: {}", problem.text())),
        }
    }

    pub(crate) fn apply_bot_created(&mut self, result: Result<BotView, Problem>) {
        match result {
            Ok(created) => {
                let name = created.name.clone();
                let id = created.id.clone();
                self.upsert_bot_view(created);
                self.work.t6.bot_settings_id = Some(id);
                self.set_notice(format!("created bot {name}"));
            }
            Err(problem) => self.set_notice(format!("create bot failed: {}", problem.text())),
        }
    }

    fn upsert_bot_view(&mut self, bot: BotView) {
        if bot.id == "default" {
            self.main_bot = Some(bot.clone());
        }
        if let Some(slot) = self.bots.iter_mut().find(|item| item.id == bot.id) {
            *slot = bot;
        } else {
            self.bots.push(bot);
        }
    }
}

pub fn resident_index(face: &str) -> usize {
    let norm = face.to_ascii_lowercase().replace(['_', '-'], " ");
    RESIDENT_FACES
        .iter()
        .position(|(k, _)| norm.contains(k))
        .unwrap_or(0)
}

pub fn resident_display(face: &str) -> &'static str {
    RESIDENT_FACES[resident_index(face)].1
}

fn next_face_key(face: &str) -> (&'static str, &'static str) {
    let next = (resident_index(face) + 1) % RESIDENT_FACES.len();
    RESIDENT_FACES[next]
}

fn slug_bot_id(name: &str) -> String {
    let mut slug: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    while slug.contains("--") {
        slug = slug.replace("--", "-");
    }
    let trimmed = slug.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "custom-bot".to_string()
    } else {
        trimmed
    }
}
