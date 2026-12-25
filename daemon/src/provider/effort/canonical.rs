//! Canonical effort vocabulary, aliases, slider parsing and native scales.

pub const EFFORT_NONE: &str = "none";
pub const EFFORT_MINIMAL: &str = "minimal";
pub const EFFORT_LOW: &str = "low";
pub const EFFORT_MEDIUM: &str = "medium";
pub const EFFORT_HIGH: &str = "high";
pub const EFFORT_MAX: &str = "max";
pub const ANTHROPIC_MIN_OUTPUT_MARGIN: u32 = 256;

const BUDGET_MINIMAL: u32 = 1_024;
const BUDGET_LOW: u32 = 2_048;
const BUDGET_MEDIUM: u32 = 4_096;
const BUDGET_HIGH: u32 = 8_192;
const BUDGET_MAX: u32 = 16_000;
const SLIDER_MAX: i64 = 100;
const SLIDER_LOW: u8 = 25;
const SLIDER_MEDIUM: u8 = 50;
const SLIDER_HIGH: u8 = 75;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanonicalEffort {
    None,
    Minimal,
    Low,
    Medium,
    High,
    Max,
    Slider(u8),
}

impl CanonicalEffort {
    /// Parse user/model input. Invalid, out-of-range, float or non-finite
    /// values fail with `invalid_reasoning_effort` before any spend.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(invalid("effort is empty"));
        }
        if trimmed.chars().all(|ch| ch.is_ascii_digit()) {
            return parse_slider(trimmed);
        }
        match trimmed.to_ascii_lowercase().as_str() {
            "none" => Ok(Self::None),
            "minimal" => Ok(Self::Minimal),
            "low" | "fast" => Ok(Self::Low),
            "medium" | "balanced" => Ok(Self::Medium),
            "high" | "deep" => Ok(Self::High),
            "max" => Ok(Self::Max),
            other => Err(invalid(&format!("unknown effort {other:?}"))),
        }
    }

    /// Canonical label recorded in routing decisions and logs.
    pub fn label(self) -> String {
        match self {
            Self::None => EFFORT_NONE.to_string(),
            Self::Minimal => EFFORT_MINIMAL.to_string(),
            Self::Low => EFFORT_LOW.to_string(),
            Self::Medium => EFFORT_MEDIUM.to_string(),
            Self::High => EFFORT_HIGH.to_string(),
            Self::Max => EFFORT_MAX.to_string(),
            Self::Slider(value) => value.to_string(),
        }
    }

    /// DeepSeek `1..=100` scale value (`0` only for disabled none).
    pub fn deepseek_value(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Minimal => 1,
            Self::Low => SLIDER_LOW,
            Self::Medium => SLIDER_MEDIUM,
            Self::High => SLIDER_HIGH,
            Self::Max => 100,
            Self::Slider(value) => value,
        }
    }

    /// Discrete tier strings for OpenAI/OpenRouter-compatible adapters.
    pub fn discrete_tier(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Minimal | Self::Low => "low",
            Self::Medium => "medium",
            Self::High | Self::Max => "high",
            Self::Slider(value) if value < 38 => "low",
            Self::Slider(value) if value < 63 => "medium",
            Self::Slider(_) => "high",
        }
    }

    /// Reasoned output headroom tier used by DeepSeek output ceiling.
    pub fn headroom_tier(self) -> &'static str {
        match self {
            Self::None | Self::Minimal | Self::Low => "low",
            Self::Medium => "medium",
            Self::High | Self::Max => "high",
            Self::Slider(value) if value < 38 => "low",
            Self::Slider(value) if value < 75 => "medium",
            Self::Slider(_) => "high",
        }
    }

    /// Anthropic thinking budget; `None` for explicit disabled effort.
    pub fn anthropic_budget(self) -> Option<u32> {
        match self {
            Self::None => None,
            Self::Minimal => Some(BUDGET_MINIMAL),
            Self::Low => Some(BUDGET_LOW),
            Self::Medium => Some(BUDGET_MEDIUM),
            Self::High => Some(BUDGET_HIGH),
            Self::Max => Some(BUDGET_MAX),
            Self::Slider(value) if value <= 20 => Some(BUDGET_MINIMAL),
            Self::Slider(value) if value <= 40 => Some(BUDGET_LOW),
            Self::Slider(value) if value <= 60 => Some(BUDGET_MEDIUM),
            Self::Slider(value) if value <= 85 => Some(BUDGET_HIGH),
            Self::Slider(_) => Some(BUDGET_MAX),
        }
    }
}

fn parse_slider(text: &str) -> Result<CanonicalEffort, String> {
    if text.len() > 3 {
        return Err(invalid(&format!("slider {text:?} is out of range")));
    }
    let value = text
        .parse::<i64>()
        .map_err(|_| invalid(&format!("slider {text:?} is not an integer")))?;
    if !(1..=SLIDER_MAX).contains(&value) {
        return Err(invalid(&format!(
            "slider {value} is outside 1..={SLIDER_MAX}"
        )));
    }
    Ok(CanonicalEffort::Slider(value as u8))
}

pub(super) fn invalid(message: &str) -> String {
    format!("invalid_reasoning_effort: {message}")
}
