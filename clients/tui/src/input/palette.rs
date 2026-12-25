use crate::app::{App, Focus, Overlay, Screen};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteAction {
    MainChat,
    Start,
    FirstRun,
    ActivityRules,
    SpendOverlay,
    RunDetail,
    CodingDiff,
    StartDaemon,
    EngineControls,
    CycleTheme,
    Help,
    Quit,
    Assistants,
    AllBots,
    Runs,
    Models,
    History,
    Search,
    NewChat,
    OpenChat(String),
    OpenBot(String),
    Feed,
    Routines,
    Files,
    CreatorStudio,
    CreatorJobs,
    CreatorQueue,
    CreatorRunWorkflow,
    CreatorPlan,
    CreatorCheck,
    CreatorNle,
    CreatorHardNo,
    Settings,
    Providers,
    Themes,
    Theme(String),
    PrivateChat,
    Posture,
    ModelPicker,
    BotSettings,
    ToggleDensity,
    OpenFile(usize),
    PerformanceMode,
    NextTab,
    PreviousTab,
    CloseTab,
    ReopenTab,
    ExportSessionMarkdown,
    ExportSessionJson,
}

pub fn palette_kind(action: &PaletteAction) -> &'static str {
    match action {
        PaletteAction::OpenChat(_) => "chat",
        PaletteAction::OpenBot(_) => "bot",
        PaletteAction::OpenFile(_) => "file",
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
            ("Main chat".into(), PaletteAction::MainChat),
            ("Start screen".into(), PaletteAction::Start),
            ("First run and connect".into(), PaletteAction::FirstRun),
            ("Go to: Assistants".into(), PaletteAction::Assistants),
            ("Go to: All bots".into(), PaletteAction::AllBots),
            ("Go to: Runs in this chat".into(), PaletteAction::Runs),
            ("Go to: Chat history".into(), PaletteAction::History),
            ("Go to: Search".into(), PaletteAction::Search),
            ("Model selection".into(), PaletteAction::Models),
            ("New chat".into(), PaletteAction::NewChat),
            (
                "Activity and standing rules".into(),
                PaletteAction::ActivityRules,
            ),
            ("Spend overlay".into(), PaletteAction::SpendOverlay),
            ("Go to: Feed".into(), PaletteAction::Feed),
            ("Go to: Routines".into(), PaletteAction::Routines),
            ("Go to: Files".into(), PaletteAction::Files),
            ("Settings".into(), PaletteAction::Settings),
            ("Providers".into(), PaletteAction::Providers),
            ("Themes".into(), PaletteAction::Themes),
            ("Private chat".into(), PaletteAction::PrivateChat),
            ("Permission posture".into(), PaletteAction::Posture),
            ("Quick model picker".into(), PaletteAction::ModelPicker),
            ("Bot settings".into(), PaletteAction::BotSettings),
            (
                "Switch density (full / compact)".into(),
                PaletteAction::ToggleDensity,
            ),
            ("Performance mode".into(), PaletteAction::PerformanceMode),
            ("Next chat tab".into(), PaletteAction::NextTab),
            ("Previous chat tab".into(), PaletteAction::PreviousTab),
            ("Close current chat tab".into(), PaletteAction::CloseTab),
            (
                "Reopen last closed chat tab".into(),
                PaletteAction::ReopenTab,
            ),
        ];
        self.append_contextual_commands(&mut items);
        items
    }

    fn append_contextual_commands(&self, items: &mut Vec<(String, PaletteAction)>) {
        if self.selected_run_id().is_some() {
            items.push(("Run detail and receipts".into(), PaletteAction::RunDetail));
            items.push(("Coding run with diff".into(), PaletteAction::CodingDiff));
        }
        if self.status.as_ref().is_some_and(|s| s.needs_start()) {
            items.push(("Start engine".into(), PaletteAction::StartDaemon));
        }
        items.push((
            "Engine controls and diagnostics".into(),
            PaletteAction::EngineControls,
        ));
        items.push(("Cycle theme".into(), PaletteAction::CycleTheme));
        items.push(("Help".into(), PaletteAction::Help));
        items.push(("Quit".into(), PaletteAction::Quit));
        for theme in &self.themes {
            items.push((
                format!("Theme: {}", theme.name),
                PaletteAction::Theme(theme.name.to_string()),
            ));
        }
        items.push((
            "Export this chat as Markdown".into(),
            PaletteAction::ExportSessionMarkdown,
        ));
        items.push((
            "Export this chat as JSON".into(),
            PaletteAction::ExportSessionJson,
        ));
        items.push(("Creator studio: open".into(), PaletteAction::CreatorStudio));
        items.push((
            "Creator studio: render jobs".into(),
            PaletteAction::CreatorJobs,
        ));
        items.push((
            "Creator studio: content queue".into(),
            PaletteAction::CreatorQueue,
        ));
        items.push((
            "Creator studio: run workflow".into(),
            PaletteAction::CreatorRunWorkflow,
        ));
        items.push((
            "Creator studio: edit plan review".into(),
            PaletteAction::CreatorPlan,
        ));
        items.push((
            "Creator studio: delivery check".into(),
            PaletteAction::CreatorCheck,
        ));
        items.push((
            "Creator studio: export NLE timeline (Resolve, Premiere XML, OTIO)".into(),
            PaletteAction::CreatorNle,
        ));
        items.push((
            "Creator studio: hard-no rules".into(),
            PaletteAction::CreatorHardNo,
        ));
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
        for (index, file) in self.work.deliverables.iter().take(10).enumerate() {
            items.push((file.name.clone(), PaletteAction::OpenFile(index)));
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
            PaletteAction::NewChat => self.overlay = Overlay::NewChat { selected: 0 },
            PaletteAction::OpenChat(chat_id) => self.open_chat(&chat_id),
            PaletteAction::OpenBot(bot_id) => self.open_assistants(Some(&bot_id)),
            PaletteAction::ActivityRules => self.open_activity(),
            PaletteAction::SpendOverlay => self.open_spend_overlay(),
            PaletteAction::Feed => self.open_feed(),
            PaletteAction::Routines => self.open_routines(),
            PaletteAction::Files => self.open_files(),
            PaletteAction::CreatorStudio => self.open_creator(None),
            PaletteAction::CreatorJobs => {
                self.open_creator(Some(crate::work::creator::CreatorPane::Jobs))
            }
            PaletteAction::CreatorQueue => {
                self.open_creator(Some(crate::work::creator::CreatorPane::Queue))
            }
            PaletteAction::CreatorRunWorkflow => {
                self.open_creator(Some(crate::work::creator::CreatorPane::Workflows));
                self.dispatch_creator_run_workflow(None);
            }
            PaletteAction::CreatorPlan => {
                self.open_creator(Some(crate::work::creator::CreatorPane::Plan))
            }
            PaletteAction::CreatorCheck => {
                self.open_creator(Some(crate::work::creator::CreatorPane::Check))
            }
            PaletteAction::CreatorNle => {
                self.open_creator(Some(crate::work::creator::CreatorPane::Plan));
                self.dispatch_nle_export(None);
            }
            PaletteAction::CreatorHardNo => {
                self.open_creator(Some(crate::work::creator::CreatorPane::Style))
            }
            PaletteAction::Settings => self.open_settings(),
            PaletteAction::Providers => self.open_providers(),
            PaletteAction::Themes => self.open_themes(),
            other => self.run_palette_secondary(other),
        }
    }

    fn run_palette_secondary(&mut self, action: PaletteAction) {
        match action {
            PaletteAction::Theme(name) => self.apply_theme_by_name(&name),
            PaletteAction::PrivateChat => self.open_private_chat(),
            PaletteAction::Posture => self.open_posture_switcher(),
            PaletteAction::ModelPicker => self.open_model_picker(false),
            PaletteAction::BotSettings => {
                let id = self.active_bot_id.clone();
                self.open_bot_settings(&id);
            }
            PaletteAction::ToggleDensity => self.toggle_density(),
            PaletteAction::OpenFile(index) => {
                self.open_files();
                self.work.files_selected = index;
                self.open_deliverable();
            }
            PaletteAction::PerformanceMode => self.toggle_performance_mode(),
            PaletteAction::NextTab => self.cycle_chat_tab(true),
            PaletteAction::PreviousTab => self.cycle_chat_tab(false),
            PaletteAction::CloseTab => self.close_active_tab(),
            PaletteAction::ReopenTab => self.reopen_last_closed_tab(),
            PaletteAction::ExportSessionMarkdown => self.dispatch_export_session("markdown", None),
            PaletteAction::ExportSessionJson => self.dispatch_export_session("json", None),
            PaletteAction::RunDetail => match self.selected_run_id() {
                Some(run_id) => self.open_run_detail(&run_id),
                None => self.set_notice("no run selected for receipts"),
            },
            PaletteAction::CodingDiff => match self.current_run_id() {
                Some(run_id) => self.open_coding(&run_id),
                None => self.set_notice("no run selected for the diff"),
            },
            PaletteAction::StartDaemon => self.dispatch_start_daemon(),
            PaletteAction::EngineControls => self.open_engine_overlay(),
            PaletteAction::CycleTheme => self.cycle_theme(),
            PaletteAction::Help => {
                self.overlay = Overlay::Help;
                self.work.help_scroll = 0;
            }
            PaletteAction::Quit => self.quit_requested = true,
            _ => {}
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
