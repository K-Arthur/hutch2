//! Caption model, deterministic word grouping and SRT/ASS generation.

use serde::{Deserialize, Serialize};

const MAX_CUE_WORDS: usize = 7;
const MAX_CUE_MS: u64 = 2_400_000;
const MAX_CUE_CHARS: usize = 48;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Word {
    pub text: String,
    pub start_us: u64,
    pub end_us: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cue {
    #[serde(default)]
    pub id: String,
    pub start_us: u64,
    pub end_us: u64,
    pub text: String,
    #[serde(default)]
    pub words: Vec<Word>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptionStyle {
    #[serde(default = "default_font")]
    pub font: String,
    #[serde(default)]
    pub font_size: Option<u32>,
    #[serde(default = "default_margin_v")]
    pub margin_v: u32,
}

impl Default for CaptionStyle {
    fn default() -> Self {
        Self {
            font: default_font(),
            font_size: None,
            margin_v: default_margin_v(),
        }
    }
}

fn default_font() -> String {
    "DejaVu Sans".to_string()
}

fn default_margin_v() -> u32 {
    24
}

pub fn cues_from_words(words: &[Word]) -> Vec<Cue> {
    let mut cues = Vec::new();
    let mut current: Vec<&Word> = Vec::new();
    for word in words {
        let text = word.text.trim();
        if text.is_empty() {
            continue;
        }
        let next_span = current
            .first()
            .map(|first| word.end_us.saturating_sub(first.start_us))
            .unwrap_or(0);
        let next_chars = current
            .iter()
            .map(|item| item.text.trim().len() + 1)
            .sum::<usize>()
            + text.len();
        let should_break = !current.is_empty()
            && (current.len() >= MAX_CUE_WORDS
                || next_span > MAX_CUE_MS
                || next_chars > MAX_CUE_CHARS);
        if should_break {
            push_cue(&mut cues, &current);
            current.clear();
        }
        current.push(word);
        let ends_sentence = text.ends_with('.') || text.ends_with('!') || text.ends_with('?');
        if ends_sentence || current.len() >= MAX_CUE_WORDS {
            push_cue(&mut cues, &current);
            current.clear();
        }
    }
    if !current.is_empty() {
        push_cue(&mut cues, &current);
    }
    cues
}

fn push_cue(cues: &mut Vec<Cue>, words: &[&Word]) {
    let Some(first) = words.first() else {
        return;
    };
    let Some(last) = words.last() else {
        return;
    };
    let text = join_words(words.iter().map(|word| word.text.as_str()));
    if text.is_empty() {
        return;
    }
    let start_us = first.start_us;
    let end_us = last.end_us.max(start_us + 1);
    cues.push(Cue {
        id: String::new(),
        start_us,
        end_us,
        text,
        words: words.iter().map(|word| (*word).clone()).collect(),
    });
}

fn join_words<'a>(words: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for raw in words {
        let word = raw.trim();
        if word.is_empty() {
            continue;
        }
        let punctuation = word
            .chars()
            .next()
            .is_some_and(|ch| matches!(ch, ',' | '.' | '!' | '?' | ';' | ':' | ')'));
        if out.is_empty() || punctuation {
            out.push_str(word);
        } else {
            out.push(' ');
            out.push_str(word);
        }
    }
    out
}

pub fn to_srt(cues: &[Cue]) -> String {
    let mut out = String::new();
    for (index, cue) in cues.iter().enumerate() {
        let text = sanitize_text(&cue.text);
        if text.is_empty() {
            continue;
        }
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            index + 1,
            srt_time(cue.start_us),
            srt_time(cue.end_us),
            text
        ));
    }
    out
}

pub fn to_ass(cues: &[Cue], canvas_width: u32, canvas_height: u32, style: &CaptionStyle) -> String {
    let font_size = style
        .font_size
        .unwrap_or_else(|| (canvas_height / 14).clamp(16, 72));
    // Up to two fifths of the canvas: a 1080x1920 caption can sit above the
    // 672 px Shorts/Reels bottom chrome (a third, 640 px, could not).
    let margin_v = style
        .margin_v
        .min(canvas_height.saturating_mul(2).saturating_div(5))
        .max(4);
    let font = ass_escape(&style.font);
    let mut out = String::new();
    out.push_str("[Script Info]\nScriptType: v4.00+\n");
    out.push_str(&format!(
        "PlayResX: {canvas_width}\nPlayResY: {canvas_height}\nWrapStyle: 2\nScaledBorderAndShadow: yes\n\n"
    ));
    out.push_str("[V4+ Styles]\n");
    out.push_str("Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n");
    out.push_str(&format!(
        "Style: Default,{font},{font_size},&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,0,2,16,16,{margin_v},1\n\n"
    ));
    out.push_str("[Events]\n");
    out.push_str(
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
    );
    for cue in cues {
        let text = sanitize_ass_text(&cue.text);
        if text.is_empty() {
            continue;
        }
        out.push_str(&format!(
            "Dialogue: 0,{},{},Default,,0,0,0,,{}\n",
            ass_time(cue.start_us),
            ass_time(cue.end_us.max(cue.start_us + 1)),
            text
        ));
    }
    out
}

pub fn sanitize_text(text: &str) -> String {
    text.chars()
        .filter(|ch| *ch == '\n' || !ch.is_control())
        .take(400)
        .collect()
}

fn sanitize_ass_text(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars().filter(|ch| !ch.is_control() || *ch == '\n') {
        match ch {
            '{' => out.push('('),
            '}' => out.push(')'),
            '\\' => out.push('/'),
            '\n' => out.push_str("\\N"),
            other => out.push(other),
        }
        if out.chars().count() >= 400 {
            break;
        }
    }
    out
}

fn ass_escape(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_ascii_graphic() || *ch == ' ')
        .filter(|ch| *ch != ',')
        .take(48)
        .collect()
}

pub fn srt_time(us: u64) -> String {
    let total_ms = us / 1_000;
    let ms = total_ms % 1_000;
    let total_seconds = total_ms / 1_000;
    let seconds = total_seconds % 60;
    let minutes = (total_seconds / 60) % 60;
    let hours = total_seconds / 3_600;
    format!("{hours:02}:{minutes:02}:{seconds:02},{ms:03}")
}

pub fn ass_time(us: u64) -> String {
    let total_cs = us / 10_000;
    let cs = total_cs % 100;
    let total_seconds = total_cs / 100;
    let seconds = total_seconds % 60;
    let minutes = (total_seconds / 60) % 60;
    let hours = total_seconds / 3_600;
    format!("{hours}:{minutes:02}:{seconds:02}.{cs:02}")
}
