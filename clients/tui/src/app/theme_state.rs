use crate::app::App;
use crate::theme::{Theme, theme_index};
use crate::work::preferences;

impl App {
    pub fn theme(&self) -> &Theme {
        &self.themes[self.theme_index.min(self.themes.len().saturating_sub(1))]
    }

    pub fn set_color(&mut self, color: bool) {
        self.color = color;
        self.dirty = true;
    }

    pub fn apply_theme(&mut self, index: usize, persist: bool) {
        if self.themes.is_empty() {
            return;
        }
        let index = index.min(self.themes.len() - 1);
        self.theme_index = index;
        self.work.themes_selected = index;
        let name = self.theme().name.to_string();
        if persist && !self.app_data.as_os_str().is_empty() {
            match preferences::save_theme(&self.app_data, &name) {
                Ok(()) => self.notice = Some(format!("Theme: {name}")),
                Err(error) => {
                    self.notice = Some(format!("Theme: {name} · could not save: {error}"))
                }
            }
        } else {
            self.notice = Some(format!("Theme: {name}"));
        }
        self.dirty = true;
    }

    pub fn apply_theme_by_name(&mut self, name: &str) {
        match theme_index(name) {
            Some(index) => self.apply_theme(index, true),
            None => self.set_notice(format!("unknown theme: {name}")),
        }
    }

    pub fn cycle_theme(&mut self) {
        if self.themes.is_empty() {
            return;
        }
        self.apply_theme((self.theme_index + 1) % self.themes.len(), true);
    }

    pub fn load_theme_preference(&mut self) {
        match preferences::load_theme(&self.app_data) {
            Ok(Some(name)) => match theme_index(&name) {
                Some(index) => {
                    self.theme_index = index;
                    self.work.themes_selected = index;
                }
                None => self.notice = Some(format!("unknown theme preference: {name}")),
            },
            Ok(None) => {}
            Err(error) => self.notice = Some(format!("theme preference unavailable: {error}")),
        }
    }
}
