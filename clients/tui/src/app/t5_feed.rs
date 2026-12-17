use crate::app::{App, Focus, Overlay, Screen};
use crate::work::feed::resolve_source_lines;

impl App {
    pub fn feed_activate(&mut self) {
        let Some(card) = self.feed_selected_card() else {
            self.set_notice("no feed card selected");
            return;
        };
        match card.kind {
            crate::work::feed::FeedCardKind::NeedsYou => {
                if !self.open_approval_moment(&card.line.source.id) {
                    self.open_feed_source();
                }
            }
            crate::work::feed::FeedCardKind::OvernightRun => {
                let run_id = card
                    .line
                    .source
                    .source_run_id()
                    .unwrap_or(&card.line.source.id)
                    .to_string();
                if self.runs.iter().any(|run| run.id == run_id) {
                    self.open_run_detail(&run_id);
                } else {
                    self.open_feed_source();
                }
            }
            crate::work::feed::FeedCardKind::FoundForYou => self.open_feed_source(),
        }
    }

    pub fn open_feed_source(&mut self) {
        let Some(card) = self.feed_selected_card() else {
            self.set_notice("no feed card selected");
            return;
        };
        let mut lines = card.line.source.lines();
        lines.push(format!("brief line: {}", card.line.text));
        lines.push(format!("line id: {}", card.line.line_id));
        if let Some(error) = &self.work.store_records_error {
            lines.push(format!("store read error: {error}"));
        }
        lines.extend(resolve_source_lines(
            &self.work.store_records,
            &card.line.source,
        ));
        self.overlay = Overlay::Source {
            title: format!("Source · {}", card.id),
            lines,
            scroll: 0,
        };
    }

    pub fn feed_discuss(&mut self) {
        let Some(card) = self.feed_selected_card() else {
            self.set_notice("no feed card selected");
            return;
        };
        let bot_id = self.main_bot_id();
        self.open_new_chat_with(&bot_id);
        if self.screen == Screen::Chat {
            self.set_composer(format!("Tell me about this feed item: {}", card.line.text));
            self.focus = Focus::Composer;
            self.set_notice("discuss draft opened · nothing sent");
        }
    }

    pub fn feed_unavailable(&mut self, action: &str, reason: &str) {
        self.set_notice(format!("blocked: {action} · {reason}"));
    }
}
