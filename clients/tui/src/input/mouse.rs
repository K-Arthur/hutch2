use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use crate::app::{App, Focus, Overlay, Screen};
use crate::ui::chat::chat_geometry;
use crate::ui::private::private_geometry;
use crate::ui::session_tabs::{self, TabHit};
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
            Screen::Chat => super::stream_nav::scroll_transcript_keep_focus(self, delta, false),
            Screen::PrivateChat => {
                super::stream_nav::scroll_transcript_keep_focus(self, delta, true)
            }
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
        match self.screen {
            Screen::Chat => self.click_chat(col, row),
            Screen::PrivateChat => self.click_private(col, row),
            Screen::Start => self.click_start(col, row),
            _ => {}
        }
    }

    fn click_start(&mut self, col: usize, row: usize) {
        let Some((x, y, width, height)) =
            crate::ui::start::composer_bounds(self, self.viewport_width, self.viewport_height)
        else {
            return;
        };
        if col >= x && col < x + width && row >= y && row < y + height {
            self.focus = Focus::Composer;
        }
    }

    fn click_chat(&mut self, col: usize, row: usize) {
        let geometry = chat_geometry(self, self.viewport_width, self.viewport_height);
        if geometry.tab_h > 0 && row == 1 {
            let main_x = geometry.content_x.saturating_sub(2);
            if let Some(TabHit::Tab(id)) =
                session_tabs::hit_test(self, main_x, geometry.content_w, col, row)
            {
                if id.starts_with("new:") {
                    let bot_id = id.trim_start_matches("new:").to_string();
                    self.open_new_chat_with(&bot_id);
                } else {
                    self.open_chat(&id);
                }
            }
            return;
        }
        if row >= geometry.composer_y && row < geometry.composer_y + geometry.composer_h {
            self.focus = Focus::Composer;
            self.stream_focus = None;
            self.work.t6.stream_inner_scroll = 0;
            self.work.t6.stream_new_below = 0;
        } else if row >= geometry.transcript_y
            && row < geometry.transcript_y + geometry.transcript_h
            && geometry.transcript_h > 0
        {
            let len = self.with_timeline(|items| items.len());
            if len > 0 {
                self.focus = Focus::Stream;
                self.stream_focus = Some(len - 1);
                self.work.t6.stream_inner_scroll = 0;
                self.work.t6.stream_new_below = 0;
            }
        }
    }

    fn click_private(&mut self, col: usize, row: usize) {
        let _ = col;
        let Some(geometry) = private_geometry(self, self.viewport_width, self.viewport_height)
        else {
            return;
        };
        if row >= geometry.composer_y && row < geometry.composer_y + geometry.composer_h {
            self.focus = Focus::Composer;
            self.private.stream_focus = None;
            self.work.t6.private_inner_scroll = 0;
        } else if row >= geometry.transcript_y
            && row < geometry.transcript_y + geometry.transcript_h
            && geometry.transcript_h > 0
        {
            let len = self.with_private_timeline(|items| items.len());
            if len > 0 {
                self.focus = Focus::Stream;
                self.private.stream_focus = Some(len - 1);
                self.work.t6.private_inner_scroll = 0;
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
                Screen::Conversations => self.open_conversations(),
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
