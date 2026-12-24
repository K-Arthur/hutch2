//! Sentence/clause chunking for streaming TTS. Text deltas are accumulated and
//! every completed sentence (or long clause) is emitted immediately so the
//! first synthesized audio starts before the full reply finishes.

const MAX_CHUNK_CHARS: usize = 160;
const CLAUSE_SPLIT_CHARS: usize = 72;
const FIRST_MAX_CHUNK_CHARS: usize = 96;
const FIRST_CLAUSE_SPLIT_CHARS: usize = 32;

#[derive(Debug, Default)]
pub struct SentenceChunker {
    buffer: String,
    max_chunk_chars: usize,
    emitted_any: bool,
}

impl SentenceChunker {
    pub fn new() -> Self {
        Self {
            buffer: String::new(),
            max_chunk_chars: MAX_CHUNK_CHARS,
            emitted_any: false,
        }
    }

    pub fn with_max(max_chunk_chars: usize) -> Self {
        Self {
            buffer: String::new(),
            max_chunk_chars: max_chunk_chars.max(16),
            emitted_any: false,
        }
    }

    pub fn reset(&mut self) {
        self.buffer.clear();
        self.emitted_any = false;
    }

    pub fn pending(&self) -> &str {
        &self.buffer
    }

    pub fn push(&mut self, delta: &str) -> Vec<String> {
        self.buffer.push_str(delta);
        let mut out = Vec::new();
        while let Some(end) = self.next_boundary() {
            let chunk: String = self.buffer.drain(..end).collect();
            let before = out.len();
            Self::emit(&mut out, &chunk);
            if out.len() > before {
                self.emitted_any = true;
            }
        }
        out
    }

    pub fn finish(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        let rest = std::mem::take(&mut self.buffer);
        if !rest.trim().is_empty() {
            for part in Self::hard_split(&rest, self.max_chunk_chars) {
                Self::emit(&mut out, &part);
            }
        }
        self.emitted_any = false;
        out
    }

    fn emit(out: &mut Vec<String>, text: &str) {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            out.push(trimmed.to_string());
        }
    }

    /// Returns the byte index just past a complete sentence/clause boundary.
    fn next_boundary(&self) -> Option<usize> {
        let clause_min = if self.emitted_any {
            CLAUSE_SPLIT_CHARS
        } else {
            FIRST_CLAUSE_SPLIT_CHARS
        };
        let max_len = if self.emitted_any {
            self.max_chunk_chars
        } else {
            self.max_chunk_chars.min(FIRST_MAX_CHUNK_CHARS)
        };
        let bytes = self.buffer.as_bytes();
        let mut clause_at: Option<usize> = None;
        let mut index = 0;
        while index < bytes.len() {
            let byte = bytes[index];
            let next = bytes.get(index + 1).copied();
            if byte == b'\n' {
                return Some(index + 1);
            }
            if matches!(byte, b'.' | b'!' | b'?' | b';' | b':' | 0xE3) {
                if byte == 0xE3 {
                    if let Some(end) = full_width_boundary(bytes, index) {
                        return Some(end);
                    }
                    index += 1;
                    continue;
                }
                if byte == b'.' && decimal_dot(bytes, index) {
                    index += 1;
                    continue;
                }
                match next {
                    None => break,
                    Some(b' ' | b'\t' | b'"' | b'\'' | b')' | b']' | b'\r' | b'\n') => {
                        return Some(index + 1);
                    }
                    _ => {}
                }
            }
            if index >= clause_min {
                if byte == b',' {
                    clause_at.get_or_insert(index + 1);
                } else if byte == 0xE2
                    && let Some(end) = dash_boundary(bytes, index)
                {
                    clause_at.get_or_insert(end);
                }
            }
            index += 1;
        }
        if bytes.len() >= max_len {
            return hard_split_point(&self.buffer, max_len);
        }
        clause_at
    }

    fn hard_split(text: &str, max: usize) -> Vec<String> {
        let mut parts = Vec::new();
        let mut rest = text;
        while rest.len() > max {
            match hard_split_point(rest, max) {
                Some(cut) => {
                    parts.push(rest[..cut].to_string());
                    rest = &rest[cut..];
                }
                None => break,
            }
        }
        parts.push(rest.to_string());
        parts
    }
}

fn decimal_dot(bytes: &[u8], index: usize) -> bool {
    let prev = index.checked_sub(1).and_then(|i| bytes.get(i)).copied();
    let next = bytes.get(index + 1).copied();
    prev.is_some_and(|byte| byte.is_ascii_digit()) && next.is_some_and(|byte| byte.is_ascii_digit())
}

fn full_width_boundary(bytes: &[u8], index: usize) -> Option<usize> {
    let end = index + 3;
    if bytes.len() < end {
        return None;
    }
    let Ok(text) = std::str::from_utf8(&bytes[index..end]) else {
        return None;
    };
    matches!(text, "。" | "！" | "？" | "；" | "：").then_some(end)
}

fn dash_boundary(bytes: &[u8], index: usize) -> Option<usize> {
    let end = index + 3;
    if bytes.len() < end {
        return None;
    }
    matches!(&bytes[index..end], [0xE2, 0x80, 0x94] | [0xE2, 0x80, 0x93]).then_some(end)
}

fn hard_split_point(text: &str, max: usize) -> Option<usize> {
    if text.len() <= max {
        return None;
    }
    let mut cut = max;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let window = &text[..cut];
    window
        .rfind(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | ':'))
        .map(|index| index + 1)
        .or(Some(cut))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_sentence_when_delta_completes_it() {
        let mut chunker = SentenceChunker::new();
        assert!(chunker.push("Hello wor").is_empty());
        let chunks = chunker.push("ld. How are you?");
        assert_eq!(chunks, vec!["Hello world.".to_string()]);
        assert_eq!(chunker.finish(), vec!["How are you?".to_string()]);
    }

    #[test]
    fn waits_on_trailing_period_until_next_delta() {
        let mut chunker = SentenceChunker::new();
        assert!(chunker.push("Three.").is_empty());
        assert_eq!(chunker.push(" Two."), vec!["Three.".to_string()]);
        assert_eq!(chunker.push(" Four"), vec!["Two.".to_string()]);
        assert_eq!(chunker.finish(), vec!["Four".to_string()]);
    }

    #[test]
    fn decimal_numbers_are_not_split() {
        let mut chunker = SentenceChunker::new();
        let chunks = chunker.push("Pi is 3.14 today. Next");
        assert_eq!(chunks, vec!["Pi is 3.14 today.".to_string()]);
    }

    #[test]
    fn long_clause_splits_at_comma_or_max_length() {
        let mut chunker = SentenceChunker::with_max(40);
        let text = "one two three four five, six seven eight nine ten eleven twelve";
        let chunks = chunker.push(text);
        assert!(!chunks.is_empty());
        assert!(chunks.iter().all(|chunk| chunk.len() <= 40));
        let mut all = chunks;
        all.extend(chunker.finish());
        assert_eq!(all.join(" "), text.replace(',', ", ").replace("  ", " "));
    }

    #[test]
    fn newline_and_full_width_punctuation_split() {
        let mut chunker = SentenceChunker::new();
        let chunks = chunker.push("第一句。第二句！\nthird");
        assert_eq!(chunks, vec!["第一句。".to_string(), "第二句！".to_string()]);
        assert_eq!(chunker.finish(), vec!["third".to_string()]);
    }

    #[test]
    fn first_clause_splits_earlier_for_lower_ttfa() {
        let mut chunker = SentenceChunker::new();
        let opening =
            "To keep this response quick and crisp, I will start right away and keep going";
        let first = chunker.push(opening);
        assert_eq!(
            first,
            vec!["To keep this response quick and crisp,".to_string()]
        );
        let second = chunker.push(" with a few more words, before wrapping up");
        assert!(
            second.is_empty(),
            "later clause uses wider threshold: {second:?}"
        );
        assert!(!chunker.finish().is_empty());
        chunker.reset();
        assert!(chunker.pending().is_empty());
    }

    #[test]
    fn first_clause_splits_on_em_dash_when_long_enough() {
        let mut chunker = SentenceChunker::new();
        let chunks =
            chunker.push("Here is a concise opening clause right now—and the rest follows");
        assert_eq!(
            chunks,
            vec!["Here is a concise opening clause right now—".to_string()]
        );
    }
}
