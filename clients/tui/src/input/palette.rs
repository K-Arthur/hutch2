use crate::app::{App, Focus, Overlay, Screen};

use super::PaletteAction;

impl App {
    pub fn palette_entries(&self, filter: &str) -> Vec<(String, PaletteAction)> {
        let mut items = vec![
            ("Main chat".to_string(), PaletteAction::MainChat),
            ("Start screen".to_string(), PaletteAction::Start),
            ("First run and connect".to_string(), PaletteAction::FirstRun),
            (
                "Activity and standing rules".to_string(),
                PaletteAction::ActivityRules,
            ),
            ("Spend overlay".to_string(), PaletteAction::SpendOverlay),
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
        let needle = filter.trim().to_lowercase();
        if needle.is_empty() {
            return items;
        }
        items
            .into_iter()
            .filter(|(label, _)| label.to_lowercase().contains(&needle))
            .collect()
    }

    pub fn switcher_entries(&self) -> Vec<String> {
        vec![format!("Main chat - {}", self.bot_name())]
    }

    pub(crate) fn run_palette_action(&mut self, action: PaletteAction) {
        match action {
            PaletteAction::MainChat => {
                self.screen = Screen::Chat;
                self.focus = Focus::Composer;
            }
            PaletteAction::Start => {
                self.screen = Screen::Start;
                self.focus = Focus::Composer;
            }
            PaletteAction::FirstRun => {
                self.screen = Screen::FirstRun;
                self.focus = Focus::Composer;
            }
            PaletteAction::ActivityRules => self.open_activity(),
            PaletteAction::SpendOverlay => self.open_spend_overlay(),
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
}
