impl super::App {
    fn sync_composer_cursor(&mut self) -> usize {
        if self.composer.len() != self.composer_seen_len {
            self.composer_cursor = self.composer.len();
        }
        if self.composer_cursor > self.composer.len()
            || !self.composer.is_char_boundary(self.composer_cursor)
        {
            self.composer_cursor = self.composer.len();
        }
        self.composer_seen_len = self.composer.len();
        self.composer_cursor
    }

    pub fn set_composer(&mut self, text: impl Into<String>) {
        self.composer = text.into();
        self.composer_cursor = self.composer.len();
        self.composer_seen_len = self.composer.len();
    }

    pub fn composer_clear(&mut self) {
        self.composer.clear();
        self.composer_cursor = 0;
        self.composer_seen_len = 0;
    }

    pub fn composer_cursor_clamped(&self) -> usize {
        if self.composer_cursor <= self.composer.len()
            && self.composer.is_char_boundary(self.composer_cursor)
        {
            self.composer_cursor
        } else {
            self.composer.len()
        }
    }

    pub fn composer_insert_char(&mut self, ch: char) {
        let cursor = self.sync_composer_cursor();
        self.composer.insert(cursor, ch);
        self.composer_cursor = cursor + ch.len_utf8();
        self.composer_seen_len = self.composer.len();
    }

    pub fn composer_insert_newline(&mut self) {
        self.composer_insert_char('\n');
        self.composer_expanded = true;
    }

    pub fn composer_backspace(&mut self) -> bool {
        let cursor = self.sync_composer_cursor();
        let Some((prev, _)) = self.composer[..cursor].char_indices().next_back() else {
            return false;
        };
        self.composer.remove(prev);
        self.composer_cursor = prev;
        self.composer_seen_len = self.composer.len();
        true
    }

    pub fn composer_delete(&mut self) -> bool {
        let cursor = self.sync_composer_cursor();
        if cursor >= self.composer.len() {
            return false;
        }
        self.composer.remove(cursor);
        self.composer_seen_len = self.composer.len();
        true
    }

    pub fn composer_move_left(&mut self) {
        let cursor = self.sync_composer_cursor();
        if let Some((prev, _)) = self.composer[..cursor].char_indices().next_back() {
            self.composer_cursor = prev;
        }
        self.composer_seen_len = self.composer.len();
    }

    pub fn composer_move_right(&mut self) {
        let cursor = self.sync_composer_cursor();
        if let Some(ch) = self.composer[cursor..].chars().next() {
            self.composer_cursor = cursor + ch.len_utf8();
        }
        self.composer_seen_len = self.composer.len();
    }

    pub fn composer_move_home(&mut self) {
        let cursor = self.sync_composer_cursor();
        self.composer_cursor = self.composer[..cursor]
            .rfind('\n')
            .map(|index| index + 1)
            .unwrap_or(0);
        self.composer_seen_len = self.composer.len();
    }

    pub fn composer_move_end(&mut self) {
        let cursor = self.sync_composer_cursor();
        self.composer_cursor = self.composer[cursor..]
            .find('\n')
            .map(|offset| cursor + offset)
            .unwrap_or(self.composer.len());
        self.composer_seen_len = self.composer.len();
    }

    pub fn composer_move_word_left(&mut self) {
        let cursor = self.sync_composer_cursor();
        self.composer_cursor = prev_word_boundary(&self.composer, cursor);
        self.composer_seen_len = self.composer.len();
    }

    pub fn composer_move_word_right(&mut self) {
        let cursor = self.sync_composer_cursor();
        self.composer_cursor = next_word_boundary(&self.composer, cursor);
        self.composer_seen_len = self.composer.len();
    }

    pub fn composer_delete_prev_word(&mut self) -> bool {
        let cursor = self.sync_composer_cursor();
        let start = prev_word_boundary(&self.composer, cursor);
        if start == cursor {
            return false;
        }
        self.composer.replace_range(start..cursor, "");
        self.composer_cursor = start;
        self.composer_seen_len = self.composer.len();
        true
    }

    pub fn composer_delete_next_word(&mut self) -> bool {
        let cursor = self.sync_composer_cursor();
        let end = next_word_boundary(&self.composer, cursor);
        if end == cursor {
            return false;
        }
        self.composer.replace_range(cursor..end, "");
        self.composer_seen_len = self.composer.len();
        true
    }
}

fn prev_word_boundary(text: &str, cursor: usize) -> usize {
    let mut index = cursor;
    for (position, ch) in text[..cursor].char_indices().rev() {
        if !ch.is_whitespace() {
            break;
        }
        index = position;
    }
    for (position, ch) in text[..index].char_indices().rev() {
        if ch.is_whitespace() {
            break;
        }
        index = position;
    }
    index
}

fn next_word_boundary(text: &str, cursor: usize) -> usize {
    let mut index = cursor;
    let tail = &text[cursor..];
    let mut chars = tail.char_indices().peekable();
    while let Some(&(position, ch)) = chars.peek() {
        if !ch.is_whitespace() {
            break;
        }
        index = cursor + position + ch.len_utf8();
        chars.next();
    }
    while let Some(&(position, ch)) = chars.peek() {
        if ch.is_whitespace() {
            break;
        }
        index = cursor + position + ch.len_utf8();
        chars.next();
    }
    index
}
