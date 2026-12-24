//! TUI live voice state driven by daemon SSE events. No polling: while the
//! voice session is inactive nothing in this module touches the channel.

use serde_json::Value;

pub const VOICE_LEVEL_HISTORY: usize = 12;

#[derive(Clone, Debug)]
pub struct VoiceView {
    pub active: bool,
    pub starting: bool,
    pub session_id: Option<String>,
    pub state: String,
    pub detail: String,
    pub session_mode: String,
    pub muted: bool,
    pub ptt_held: bool,
    pub partial: String,
    pub final_text: String,
    pub error: Option<String>,
    pub level: f32,
    pub levels: Vec<f32>,
    pub notice: Option<String>,
}

impl Default for VoiceView {
    fn default() -> Self {
        Self {
            active: false,
            starting: false,
            session_id: None,
            state: "idle".to_string(),
            detail: String::new(),
            session_mode: "hands_free".to_string(),
            muted: false,
            ptt_held: false,
            partial: String::new(),
            final_text: String::new(),
            error: None,
            level: 0.0,
            levels: vec![0.08; VOICE_LEVEL_HISTORY],
            notice: None,
        }
    }
}

impl VoiceView {
    pub fn visible(&self) -> bool {
        self.active || self.starting || self.error.is_some()
    }

    pub fn begin(&mut self, session_mode: &str) {
        *self = Self::default();
        self.starting = true;
        self.active = true;
        self.session_mode = session_mode.to_string();
        self.state = "listening".to_string();
    }

    pub fn display_state(&self) -> &'static str {
        if self.error.is_some() {
            return "error";
        }
        if self.starting {
            return "starting";
        }
        match self.state.as_str() {
            "listening" if self.muted => "muted",
            "listening" => "listening",
            "thinking" => "thinking",
            "speaking" => "speaking",
            "interrupted" => "interrupted",
            "error" => "error",
            _ => "idle",
        }
    }

    pub fn state_word(&self) -> &'static str {
        match self.display_state() {
            "listening" => "Listening",
            "thinking" => "Thinking",
            "speaking" => "Speaking",
            "muted" => "Muted",
            "interrupted" => "Interrupted",
            "error" => "Voice error",
            "starting" => "Starting",
            _ => "Idle",
        }
    }

    pub fn state_glyph(&self, unicode: bool) -> char {
        match self.display_state() {
            "listening" => {
                if unicode {
                    '\u{25cf}'
                } else {
                    '*'
                }
            }
            "thinking" | "starting" => {
                if unicode {
                    '\u{25d0}'
                } else {
                    '~'
                }
            }
            "speaking" => {
                if unicode {
                    '\u{25b6}'
                } else {
                    '>'
                }
            }
            "muted" => {
                if unicode {
                    '\u{2298}'
                } else {
                    'x'
                }
            }
            "interrupted" => {
                if unicode {
                    '\u{25d0}'
                } else {
                    '~'
                }
            }
            "error" => {
                if unicode {
                    '\u{2715}'
                } else {
                    'x'
                }
            }
            _ => {
                if unicode {
                    '\u{25cb}'
                } else {
                    '.'
                }
            }
        }
    }

    pub fn mode_label(&self) -> &'static str {
        match self.session_mode.as_str() {
            "push_to_talk" => "push-to-talk",
            _ => "hands-free",
        }
    }

    pub fn meter(&self, unicode: bool, cells: usize) -> String {
        let braille = [
            '\u{2801}', '\u{2803}', '\u{2807}', '\u{2847}', '\u{28c7}', '\u{28e7}', '\u{28f7}',
            '\u{28ff}',
        ];
        let ascii = ['.', ':', '-', '=', '+', '*', '#', '@'];
        let state = self.display_state();
        let base = match state {
            "muted" | "error" | "idle" => 0.04,
            "thinking" | "starting" | "interrupted" => 0.18,
            _ => 0.0,
        };
        let len = self.levels.len();
        let start = len.saturating_sub(cells);
        let mut out = String::new();
        for index in 0..cells {
            let sample = self.levels.get(start + index).copied().unwrap_or(0.08);
            let scaled = (sample.max(base) * 0.92).clamp(0.0, 1.0);
            let slot = (scaled * (braille.len() - 1) as f32).round() as usize;
            let glyph = if unicode {
                braille[slot.min(braille.len() - 1)]
            } else {
                ascii[slot.min(ascii.len() - 1)]
            };
            out.push(glyph);
        }
        out
    }

    pub fn summary(&self) -> String {
        super::voice_text::summary(self)
    }

    pub fn apply_snapshot(&mut self, snapshot: &Value) {
        self.starting = false;
        self.active = true;
        if let Some(id) = snapshot.get("session_id").and_then(Value::as_str) {
            self.session_id = Some(id.to_string());
        }
        self.apply_common(snapshot);
        if snapshot.get("state").and_then(Value::as_str) != Some("error") {
            self.error = None;
        }
    }

    fn apply_common(&mut self, data: &Value) {
        if let Some(state) = data.get("state").and_then(Value::as_str) {
            self.state = state.to_string();
            self.starting = false;
            self.active = state != "idle";
        }
        if let Some(detail) = data.get("detail").and_then(Value::as_str) {
            self.detail = detail.to_string();
        }
        if let Some(muted) = data.get("muted").and_then(Value::as_bool) {
            self.muted = muted;
        }
        if let Some(mode) = data.get("session_mode").and_then(Value::as_str) {
            self.session_mode = mode.to_string();
        }
        if let Some(value) = data.get("partial") {
            self.partial = value.as_str().unwrap_or("").to_string();
        }
        if let Some(error) = data.get("error").and_then(Value::as_object) {
            let code = error
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or("voice_error");
            let message = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Voice failed");
            self.error = Some(format!("{code}: {message}"));
        }
    }

    pub fn apply_event(&mut self, name: &str, data: &Value) -> bool {
        self.notice = None;
        match name {
            "voice.state" => {
                self.apply_common(data);
                if self.state != "error" {
                    self.error = None;
                }
                if self.state == "idle" {
                    self.starting = false;
                }
            }
            "voice.partial" => {
                self.apply_common(data);
                if let Some(partial) = data.get("partial").and_then(Value::as_str) {
                    self.partial = partial.to_string();
                }
                self.error = None;
            }
            "voice.final" => {
                self.apply_common(data);
                if let Some(text) = data.get("text").and_then(Value::as_str) {
                    self.final_text = text.trim().to_string();
                }
                self.partial.clear();
                self.error = None;
            }
            "voice.level" => self.apply_level(data),
            "voice.error" => {
                self.apply_common(data);
                if self.error.is_none() {
                    self.error = Some("voice_error: Voice failed".to_string());
                }
                self.state = "error".to_string();
                self.starting = false;
            }
            "voice.transport" => {
                let message = data
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("the voice stream closed");
                self.error = Some(format!("voice_stream_closed: {message}"));
                self.starting = false;
            }
            _ => return false,
        }
        true
    }

    fn apply_level(&mut self, data: &Value) {
        self.apply_common(data);
        let rms = data.get("rms").and_then(Value::as_f64).unwrap_or(0.0);
        let level = if rms <= 0.0 {
            0.0
        } else {
            ((rms.sqrt() * 2.4) as f32).clamp(0.0, 1.0)
        };
        self.level = level;
        if self.levels.len() >= VOICE_LEVEL_HISTORY {
            self.levels.remove(0);
        }
        self.levels.push(level);
    }

    pub fn fail(&mut self, problem: &crate::model::Problem) {
        self.active = false;
        self.starting = false;
        self.ptt_held = false;
        self.error = Some(problem.text());
        self.state = "error".to_string();
    }

    pub fn stopped(&mut self) {
        *self = Self {
            notice: Some("voice mode stopped".to_string()),
            ..Self::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sse_events_drive_state_partial_muted_and_levels() {
        let mut voice = VoiceView::default();
        assert!(!voice.visible());
        voice.begin("hands_free");
        voice.apply_snapshot(&json!({"session_id":"voice-1","state":"listening","session_mode":"hands_free","muted":false}));
        assert_eq!(voice.display_state(), "listening");
        voice.apply_event(
            "voice.partial",
            &json!({"state":"listening","partial":"move my three", "muted":false}),
        );
        assert!(voice.summary().contains("move my three"));
        voice.apply_event(
            "voice.final",
            &json!({"state":"thinking","text":"Move my three o'clock.", "muted":false}),
        );
        assert_eq!(voice.display_state(), "thinking");
        assert_eq!(voice.summary(), "you: Move my three o'clock.");
        voice.apply_event("voice.state", &json!({"state":"listening","muted":true}));
        assert_eq!(voice.display_state(), "muted");
        voice.apply_event(
            "voice.level",
            &json!({"state":"listening","muted":false,"rms":0.25}),
        );
        assert!(voice.level > 0.5);
        assert_eq!(voice.meter(true, 12).chars().count(), 12);
        voice.apply_event("voice.state", &json!({"state":"idle"}));
        assert!(!voice.active);
    }

    #[test]
    fn error_event_is_visible_and_dismissable_by_stop() {
        let mut voice = VoiceView::default();
        voice.apply_event("voice.error", &json!({"state":"error","error":{"code":"voice_model_missing","message":"install a model"}}));
        assert!(voice.visible());
        assert_eq!(voice.display_state(), "error");
        assert!(voice.summary().contains("Voice models are not installed"));
        assert_eq!(
            crate::work::voice_text::error_code(&voice),
            Some("voice_model_missing")
        );
        voice.stopped();
        assert!(!voice.visible());
    }
}
