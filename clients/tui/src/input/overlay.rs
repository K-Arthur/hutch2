use super::*;

impl App {
    pub(super) fn overlay_key(&mut self, key: KeyEvent) {
        match self.overlay.clone() {
            Overlay::None => {}
            Overlay::Help => {
                if key.code == KeyCode::Esc
                    || (key.modifiers.contains(KeyModifiers::CONTROL)
                        && matches!(key.code, KeyCode::Char('/')))
                {
                    self.overlay = Overlay::None;
                } else if key.code == KeyCode::Char('q') && key.modifiers.is_empty() {
                    self.quit_requested = true;
                }
            }
            Overlay::Palette { filter, selected } => {
                self.palette_overlay_key(key, filter, selected);
            }
            Overlay::Switcher { mut selected } => {
                match key.code {
                    KeyCode::Esc => self.overlay = Overlay::None,
                    KeyCode::Down | KeyCode::Char('j') => selected += 1,
                    KeyCode::Up | KeyCode::Char('k') => selected = selected.saturating_sub(1),
                    KeyCode::Enter => {
                        self.screen = Screen::Chat;
                        self.focus = Focus::Composer;
                        self.overlay = Overlay::None;
                    }
                    _ => {}
                }
                if !matches!(self.overlay, Overlay::None) {
                    self.overlay = Overlay::Switcher { selected };
                }
            }
        }
    }
    fn palette_overlay_key(&mut self, key: KeyEvent, mut filter: String, mut selected: usize) {
        match key.code {
            KeyCode::Esc => {
                self.overlay = Overlay::None;
            }
            KeyCode::Enter => {
                let entries = self.palette_entries(&filter);
                if let Some((_, action)) = entries
                    .get(selected.min(entries.len().saturating_sub(1)))
                    .cloned()
                {
                    self.overlay = Overlay::None;
                    self.run_palette_action(action);
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let len = self.palette_entries(&filter).len();
                if len > 0 {
                    selected = (selected + 1).min(len - 1);
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                selected = selected.saturating_sub(1);
            }
            KeyCode::Backspace => {
                filter.pop();
                selected = 0;
            }
            KeyCode::Char('q') if filter.is_empty() && key.modifiers.is_empty() => {
                self.quit_requested = true;
            }
            KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                filter.push(ch);
                selected = 0;
            }
            _ => {}
        }
        if !matches!(self.overlay, Overlay::None) {
            self.overlay = Overlay::Palette { filter, selected };
        }
    }

    pub fn palette_entries(&self, filter: &str) -> Vec<(String, PaletteAction)> {
        let mut items = vec![
            ("Main chat".to_string(), PaletteAction::MainChat),
            ("Start screen".to_string(), PaletteAction::Start),
            ("First run and connect".to_string(), PaletteAction::FirstRun),
        ];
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

    fn run_palette_action(&mut self, action: PaletteAction) {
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
            PaletteAction::StartDaemon => self.dispatch_start_daemon(),
            PaletteAction::CycleTheme => self.cycle_theme(),
            PaletteAction::Help => self.overlay = Overlay::Help,
            PaletteAction::Quit => self.quit_requested = true,
        }
    }
}
