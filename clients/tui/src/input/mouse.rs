use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use crate::app::{App, Focus, Overlay, Screen};
use crate::ui::sidebar::sidebar_click_target;
use crate::ui::sidebar_sections::SidebarTarget;

impl App {
    pub fn handle_mouse(&mut self, mouse: MouseEvent) {
        match mouse.kind {
            MouseEventKind::ScrollUp => self.mouse_scroll(-1),
            MouseEventKind::ScrollDown => self.mouse_scroll(1),
            MouseEventKind::Down(MouseButton::Left) => {
                self.mouse_click(mouse.column as usize, mouse.row as usize);
            }
            _ => {}
        }
    }

    fn mouse_scroll(&mut self, delta: isize) {
        if self.overlay != Overlay::None {
            let code = if delta < 0 {
                KeyCode::Up
            } else {
                KeyCode::Down
            };
            self.overlay_key(KeyEvent::new(code, KeyModifiers::NONE));
            return;
        }
        match self.screen {
            Screen::Chat => self.scroll_chat_by(delta, false),
            Screen::PrivateChat => self.scroll_chat_by(delta, true),
            _ => {
                let code = if delta < 0 {
                    KeyCode::Up
                } else {
                    KeyCode::Down
                };
                self.on_key(KeyEvent::new(code, KeyModifiers::NONE));
            }
        }
    }

    fn scroll_chat_by(&mut self, delta: isize, private: bool) {
        let items = if private {
            self.private_timeline()
        } else {
            self.timeline()
        };
        if items.is_empty() {
            return;
        }
        let current = if private {
            self.private.stream_focus.unwrap_or(items.len() - 1)
        } else {
            self.stream_focus.unwrap_or(items.len() - 1)
        };
        let next = super::stream_nav::step_or_scroll(self, &items, current, delta, private);
        if private {
            self.focus = Focus::Stream;
            self.private.stream_focus = Some(next);
        } else {
            self.focus = Focus::Stream;
            self.stream_focus = Some(next);
            super::stream_nav::update_new_below(self, &items);
        }
    }

    fn mouse_click(&mut self, col: usize, row: usize) {
        if self.overlay != Overlay::None {
            return;
        }
        let compact = self.layout_compact_for(self.viewport_width, self.viewport_height);
        let sidebar_w = if !compact
            && self.sidebar_visible
            && !matches!(self.screen, Screen::Start | Screen::FirstRun)
        {
            30.min(self.viewport_width / 2)
        } else {
            0
        };
        if col < sidebar_w
            && let Some(target) = sidebar_click_target(self, row, self.viewport_height)
        {
            self.activate_sidebar_target(target);
            return;
        }
        if matches!(self.screen, Screen::Chat | Screen::PrivateChat) && col >= sidebar_w {
            let composer_top = self.viewport_height.saturating_sub(4);
            if row >= composer_top {
                self.focus = Focus::Composer;
                if self.screen == Screen::Chat {
                    self.stream_focus = None;
                    self.work.t6.stream_inner_scroll = 0;
                    self.work.t6.stream_new_below = 0;
                } else {
                    self.private.stream_focus = None;
                }
            } else if row > 0 {
                let len = if self.screen == Screen::PrivateChat {
                    self.private_timeline().len()
                } else {
                    self.timeline().len()
                };
                if len > 0 {
                    self.focus = Focus::Stream;
                    if self.screen == Screen::PrivateChat {
                        self.private.stream_focus = Some(len - 1);
                    } else {
                        self.stream_focus = Some(len - 1);
                        self.work.t6.stream_new_below = 0;
                    }
                }
            }
        }
    }

    fn activate_sidebar_target(&mut self, target: SidebarTarget) {
        match target {
            SidebarTarget::NewChat => self.overlay = Overlay::NewChat { selected: 0 },
            SidebarTarget::PrivateChat => self.open_private_chat(),
            SidebarTarget::Screen(screen) => match screen {
                Screen::Feed => self.open_feed(),
                Screen::Activity => self.open_activity(),
                Screen::Assistants => self.open_assistants(None),
                Screen::Routines => self.open_routines(),
                Screen::Files => self.open_files(),
                Screen::Search => self.open_search(),
                Screen::History => self.open_history(),
                Screen::Settings => self.open_settings(),
                Screen::Themes => self.open_themes(),
                _ => {}
            },
            SidebarTarget::Bot(bot_id) => self.open_assistants(Some(&bot_id)),
            SidebarTarget::Chat(chat_id) => self.open_chat(&chat_id),
        }
    }
}
