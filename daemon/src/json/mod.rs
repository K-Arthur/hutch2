//! Minimal JSON value, parser and serializer for the ACP channel and the
//! supervisor's own records. No third-party dependency.

mod parser;
mod write;

pub use parser::{JsonError, parse};

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn string(value: impl Into<String>) -> Self {
        Self::String(value.into())
    }

    pub fn array(items: Vec<Json>) -> Self {
        Self::Array(items)
    }

    pub fn object(entries: Vec<(&str, Json)>) -> Self {
        Self::Object(
            entries
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
        )
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Self::Object(entries) => entries
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Json> {
        match self {
            Self::Object(entries) => entries
                .iter_mut()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Int(value) if *value >= 0 => Some(*value as u64),
            _ => None,
        }
    }

    pub fn as_u32(&self) -> Option<u32> {
        self.as_u64().and_then(|value| u32::try_from(value).ok())
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Int(value) => Some(*value as f64),
            Self::Float(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&[(String, Json)]> {
        match self {
            Self::Object(entries) => Some(entries),
            _ => None,
        }
    }
}

impl From<&str> for Json {
    fn from(value: &str) -> Self {
        Self::String(value.to_string())
    }
}

impl From<&String> for Json {
    fn from(value: &String) -> Self {
        Self::String(value.clone())
    }
}

impl From<i32> for Json {
    fn from(value: i32) -> Self {
        Self::Int(i64::from(value))
    }
}

impl From<String> for Json {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

impl From<i64> for Json {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<u64> for Json {
    fn from(value: u64) -> Self {
        match i64::try_from(value) {
            Ok(value) => Self::Int(value),
            Err(_) => Self::Float(value as f64),
        }
    }
}

impl From<u32> for Json {
    fn from(value: u32) -> Self {
        Self::Int(i64::from(value))
    }
}

impl From<u16> for Json {
    fn from(value: u16) -> Self {
        Self::Int(i64::from(value))
    }
}

impl From<usize> for Json {
    fn from(value: usize) -> Self {
        Self::from(value as u64)
    }
}

impl From<f64> for Json {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

impl From<bool> for Json {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl<T: Into<Json>> From<Option<T>> for Json {
    fn from(value: Option<T>) -> Self {
        match value {
            Some(value) => value.into(),
            None => Self::Null,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_integer_past_i64_parses_as_a_float_like_a_large_u64_does() {
        // agent-browser reports a 64-bit unsigned launch hash; a document that
        // carries one must still parse.
        let value = parse(r#"{"launchHash":14126688333786106129,"n":-3}"#).expect("parse");
        assert_eq!(value.get("launchHash").and_then(Json::as_i64), None);
        assert!(matches!(value.get("launchHash"), Some(Json::Float(_))));
        assert_eq!(value.get("n").and_then(Json::as_i64), Some(-3));
        assert_eq!(
            value.get("launchHash"),
            Some(&Json::from(14_126_688_333_786_106_129u64))
        );
    }

    #[test]
    fn parses_nested_values() {
        let value = parse(r#"{"a":[1,true,null,"x\n\u263a"],"b":{"c":2.5}}"#).expect("parse");
        assert_eq!(
            value.get("a").and_then(Json::as_array).map(<[Json]>::len),
            Some(4)
        );
        assert_eq!(
            value
                .get("a")
                .and_then(Json::as_array)
                .and_then(|a| a[0].as_i64()),
            Some(1)
        );
        assert_eq!(
            value
                .get("a")
                .and_then(Json::as_array)
                .and_then(|a| a[3].as_str()),
            Some("x\n☺")
        );
        assert_eq!(
            value
                .get("b")
                .and_then(|b| b.get("c"))
                .map(|c| matches!(c, Json::Float(_))),
            Some(true)
        );
    }

    #[test]
    fn round_trips_through_display() {
        let source = Json::object(vec![
            ("name", Json::string("daemon")),
            ("pid", Json::from(42)),
            ("ready", Json::from(true)),
            ("note", Json::string("quote \" and \\ and \u{1}")),
        ]);
        let text = source.to_string();
        assert_eq!(parse(&text).expect("reparse"), source);
    }

    #[test]
    fn rejects_malformed_input() {
        assert!(parse("{").is_err());
        assert!(parse("[1,]").is_err());
        assert!(parse("{\"a\":}").is_err());
        assert!(parse("01").is_err());
        assert!(parse("1e999").is_err());
        assert!(parse("\"\\uD800\"").is_err());
    }

    #[test]
    fn surrogate_pair_becomes_one_character() {
        let value = parse("\"\\uD83D\\uDE00\"").expect("parse");
        assert_eq!(value.as_str(), Some("😀"));
    }
}
