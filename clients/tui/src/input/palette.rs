use crate::app::{App, Focus, Overlay, Screen};

use super::PaletteAction;

pub fn palette_kind(action: &PaletteAction) -> &'static str {
    match action {
        PaletteAction::OpenChat(_) => "chat",
        PaletteAction::OpenBot(_) => "bot",
        _ => "command",
    }
}

impl App {
    pub fn palette_entries(&self, filter: &str) -> Vec<(String, PaletteAction)> {
        let mut items = self.command_entries();
        items.extend(self.dynamic_entries());
        let needle = filter.trim().to_lowercase();
        if needle.is_empty() {
            return items;
        }
        items
            .into_iter()
            .filter(|(label, _)| label.to_lowercase().contains(&needle))
            .collect()
    }

    fn command_entries(&self) -> Vec<(String, PaletteAction)> {
        let mut items = vec![
            ("Main chat".to_string(), PaletteAction::MainChat),
            ("Start screen".to_string(), PaletteAction::Start),
            ("First run and connect".to_string(), PaletteAction::FirstRun),
            ("Go to: Assistants".to_string(), PaletteAction::Assistants),
            ("Go to: All bots".to_string(), PaletteAction::AllBots),
            ("Go to: Runs in this chat".to_string(), PaletteAction::Runs),
            ("Go to: Chat history".to_string(), PaletteAction::History),
            ("Go to: Search".to_string(), PaletteAction::Search),
            ("Model selection".to_string(), PaletteAction::Models),
            ("New chat".to_string(), PaletteAction::NewChat),
            (
                "Activity and standing rules".to_string(),
                PaletteAction::ActivityRules,
            ),
            ("Spend overlay".to_string(), PaletteAction::SpendOverlay),
            ("Go to: Feed".to_string(), PaletteAction::Feed),
            ("Go to: Routines".to_string(), PaletteAction::Routines),
            ("Go to: Files".to_string(), PaletteAction::Files),
            ("Settings".to_string(), PaletteAction::Settings),
            ("Providers".to_string(), PaletteAction::Providers),
            ("Themes".to_string(), PaletteAction::Themes),
            ("Private chat".to_string(), PaletteAction::PrivateChat),
            (
                "Performance mode".to_string(),
                PaletteAction::PerformanceMode,
            ),
        ];
        if self.selected_run_id().is_some() {
            items.push((
                "Run detail and receipts".to_string(),
                PaletteAction::RunDetail,
            ));
            items.push((
                "Coding run with diff".to_string(),
                PaletteAction::CodingDiff,
            ));
        }
        if self
            .status
            .as_ref()
            .is_some_and(|status| status.needs_start())
        {
            items.push(("Start engine".to_string(), PaletteAction::StartDaemon));
        }
        items.push(("Cycle theme".to_string(), PaletteAction::CycleTheme));
        items.push(("Help".to_string(), PaletteAction::Help));
        items.push(("Quit".to_string(), PaletteAction::Quit));
        for theme in &self.themes {
            items.push((
                format!("Theme: {}", theme.name),
                PaletteAction::Theme(theme.name.to_string()),
            ));
        }
        items
    }

    fn dynamic_entries(&self) -> Vec<(String, PaletteAction)> {
        let mut items = Vec::new();
        for chat in self.public_chats() {
            let bot = self.bot_label(&chat.bot_id);
            items.push((
                format!("Chat · {bot} · {}", chat.title),
                PaletteAction::OpenChat(chat.id),
            ));
        }
        for bot in self.new_chat_bots() {
            items.push((
                format!("Bot · {}", bot.name),
                PaletteAction::OpenBot(bot.id),
            ));
        }
        items
    }

    pub(crate) fn run_palette_action(&mut self, action: PaletteAction) {
        match action {
            PaletteAction::MainChat => self.goto_main_chat(),
            PaletteAction::Start => {
                self.screen = Screen::Start;
                self.focus = Focus::Composer;
            }
            PaletteAction::FirstRun => {
                self.screen = Screen::FirstRun;
                self.focus = Focus::Composer;
            }
            PaletteAction::Assistants => self.open_assistants(None),
            PaletteAction::AllBots => self.open_all_bots(),
            PaletteAction::Runs => self.open_runs(),
            PaletteAction::Models => self.open_models(),
            PaletteAction::History => self.open_history(),
            PaletteAction::Search => self.open_search(),
            PaletteAction::NewChat => {
                self.overlay = Overlay::NewChat { selected: 0 };
            }
            PaletteAction::OpenChat(chat_id) => self.open_chat(&chat_id),
            PaletteAction::OpenBot(bot_id) => self.open_assistants(Some(&bot_id)),
            PaletteAction::ActivityRules => self.open_activity(),
            PaletteAction::SpendOverlay => self.open_spend_overlay(),
            PaletteAction::Feed => self.open_feed(),
            PaletteAction::Routines => self.open_routines(),
            PaletteAction::Files => self.open_files(),
            PaletteAction::Settings => self.open_settings(),
            PaletteAction::Providers => self.open_providers(),
            PaletteAction::Themes => self.open_themes(),
            PaletteAction::Theme(name) => self.apply_theme_by_name(&name),
            PaletteAction::PrivateChat => self.open_private_chat(),
            PaletteAction::PerformanceMode => self.toggle_performance_mode(),
            PaletteAction::RunDetail => {
                if let Some(run_id) = self.selected_run_id() {
                    self.open_run_detail(&run_id);
                } else {
                    self.set_notice("no run selected for receipts");
                }
            }
            PaletteAction::CodingDiff => {
                if let Some(run_id) = self.current_run_id() {
                    self.open_coding(&run_id);
                } else {
                    self.set_notice("no run selected for the diff");
                }
            }
            PaletteAction::StartDaemon => self.dispatch_start_daemon(),
            PaletteAction::CycleTheme => self.cycle_theme(),
            PaletteAction::Help => {
                self.overlay = Overlay::Help;
                self.work.help_scroll = 0;
            }
            PaletteAction::Quit => self.quit_requested = true,
        }
    }

    fn goto_main_chat(&mut self) {
        self.overlay = Overlay::None;
        if self.chats().iter().any(|chat| chat.id == "main") {
            self.open_chat("main");
            return;
        }
        self.active_chat_id = "main".to_string();
        self.active_bot_id = self.main_bot_id();
        self.screen = Screen::Chat;
        self.focus = Focus::Composer;
    }
}
