//! Feed instructions as the daemon owns them (`/v1/feed/instructions`).
//!
//! The daemon keeps every version; the newest version is the current text.
//! The terminal never keeps a local copy, so a failed read is an error state,
//! not an empty document.

use serde::Deserialize;

pub const STARTERS: [&str; 4] = [
    "Design jobs near me",
    "Free meetups this week",
    "Game tickets under a price",
    "Giveaways I can enter",
];

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct FeedVersion {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub saved_at: String,
}

impl FeedVersion {
    /// Label shown in the editor's earlier-versions list.
    pub fn label_or_id(&self) -> &str {
        if self.label.trim().is_empty() {
            &self.id
        } else {
            &self.label
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct FeedInstructionsView {
    #[serde(default)]
    pub exists: bool,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub versions: Vec<FeedVersion>,
}

impl FeedInstructionsView {
    /// One readable line for the rail and why panel; never the whole body.
    pub fn excerpt(&self, max_chars: usize) -> String {
        let first = self
            .content
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("");
        if first.is_empty() {
            return "none saved yet".to_string();
        }
        let mut out: String = first.chars().take(max_chars).collect();
        if first.chars().count() > max_chars {
            out.push_str("...");
        }
        out
    }

    pub fn latest_version_id(&self) -> Option<&str> {
        self.versions.first().map(|version| version.id.as_str())
    }
}

/// One editable draft of the instructions, built from the daemon view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedEditorDraft {
    pub content: String,
    pub label: String,
    pub cursor: usize,
}

impl FeedEditorDraft {
    pub fn from_view(view: &FeedInstructionsView) -> Self {
        let content = view.content.clone();
        let cursor = content.chars().count();
        Self {
            content,
            label: String::new(),
            cursor,
        }
    }

    pub fn cursor_byte(&self) -> usize {
        self.content
            .char_indices()
            .nth(self.cursor)
            .map(|(index, _)| index)
            .unwrap_or(self.content.len())
    }

    pub fn insert_char(&mut self, ch: char) {
        let byte = self.cursor_byte();
        self.content.insert(byte, ch);
        self.cursor += 1;
    }

    pub fn insert_str(&mut self, text: &str) {
        let byte = self.cursor_byte();
        self.content.insert_str(byte, text);
        self.cursor += text.chars().count();
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let byte = self.cursor_byte();
        let previous = self
            .content
            .char_indices()
            .nth(self.cursor - 1)
            .map(|(index, _)| index)
            .unwrap_or(byte);
        self.content.replace_range(previous..byte, "");
        self.cursor -= 1;
    }

    pub fn delete(&mut self) {
        let byte = self.cursor_byte();
        let mut chars = self.content[byte..].chars();
        if let Some(ch) = chars.next() {
            self.content.replace_range(byte..byte + ch.len_utf8(), "");
        }
    }

    pub fn move_left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn move_right(&mut self) {
        self.cursor = (self.cursor + 1).min(self.content.chars().count());
    }

    pub fn move_line(&mut self, delta: isize) {
        let (line, column) = self.cursor_line_column();
        let lines: Vec<&str> = self.content.split('\n').collect();
        let target = if delta < 0 {
            line.saturating_sub(delta.unsigned_abs())
        } else {
            (line + delta as usize).min(lines.len().saturating_sub(1))
        };
        let mut offset = 0usize;
        for (index, text) in lines.iter().enumerate() {
            if index == target {
                self.cursor = offset + column.min(text.chars().count());
                return;
            }
            offset += text.chars().count() + 1;
        }
        self.cursor = self.content.chars().count();
    }

    pub fn line_start(&mut self) {
        let (_, column) = self.cursor_line_column();
        self.cursor = self.cursor.saturating_sub(column);
    }

    pub fn line_end(&mut self) {
        let (line, _) = self.cursor_line_column();
        let lines: Vec<&str> = self.content.split('\n').collect();
        let mut offset = 0usize;
        for (index, text) in lines.iter().enumerate() {
            if index == line {
                self.cursor = offset + text.chars().count();
                return;
            }
            offset += text.chars().count() + 1;
        }
    }

    pub fn cursor_line_column(&self) -> (usize, usize) {
        let mut line = 0usize;
        let mut column = 0usize;
        for (index, ch) in self.content.chars().enumerate() {
            if index >= self.cursor {
                break;
            }
            if ch == '\n' {
                line += 1;
                column = 0;
            } else {
                column += 1;
            }
        }
        (line, column)
    }

    pub fn line_count(&self) -> usize {
        self.content.split('\n').count().max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_cursor_edits_unicode_and_newlines_safely() {
        let mut draft = FeedEditorDraft {
            content: String::new(),
            label: String::new(),
            cursor: 0,
        };
        draft.insert_str("first");
        draft.insert_char('\n');
        draft.insert_str("caf\u{00e9} \u{1f331}");
        assert_eq!(draft.cursor_line_column(), (1, 6));
        draft.move_left();
        draft.backspace();
        draft.insert_char('!');
        draft.move_line(-1);
        draft.line_start();
        draft.insert_str("> ");
        assert_eq!(draft.content, "> first\ncaf\u{00e9}!\u{1f331}");
        draft.move_line(1);
        draft.line_end();
        draft.backspace();
        assert_eq!(draft.cursor_line_column().0, 1);
    }

    #[test]
    fn instructions_parse_and_excerpt() {
        let view: FeedInstructionsView = serde_json::from_str(
            r#"{"exists":true,"content":"\n  Design jobs\nmore","updated_at":"2026-12-23T01:00:00Z","versions":[{"id":"v-2","label":"Draft","saved_at":"2026-12-23T01:00:00Z"}]}"#,
        )
        .expect("view");
        assert_eq!(view.excerpt(8), "Design j...");
        assert_eq!(view.latest_version_id(), Some("v-2"));
        assert_eq!(view.versions[0].label_or_id(), "Draft");
    }
}
