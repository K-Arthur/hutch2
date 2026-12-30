//! The redacted approval picture and its payload. The page is a hostile
//! place: every page string is passed as a JSON string literal, never pasted
//! into script source, and the overlay is removed again after one screenshot.

use crate::json::Json;

use super::classify::Classified;
use super::screenshots::Metadata;

pub use super::scripts::overlay_script;

/// The oldest target strings kept on an approval; page text is untrusted data
/// and must not be able to fill the transcript record.
const MAX_ACTOR: usize = 80;
const MAX_ROLE: usize = 40;
const MAX_NAME: usize = 200;
const MAX_URL: usize = 2048;

fn short(value: &str, limit: usize) -> String {
    value.chars().take(limit).collect()
}

pub fn box_json(rect: Option<(f64, f64, f64, f64)>) -> Json {
    match rect {
        Some((x, y, width, height)) if width > 0.0 && height > 0.0 => Json::object(vec![
            ("x", Json::from(x)),
            ("y", Json::from(y)),
            ("width", Json::from(width)),
            ("height", Json::from(height)),
        ]),
        _ => Json::Null,
    }
}

/// The C4 payload stored on the approval record and served to clients.
pub fn payload(
    actor: &str,
    intent: &str,
    judged: &Classified,
    rect: Option<(f64, f64, f64, f64)>,
    screenshot: Option<&Metadata>,
) -> Json {
    Json::object(vec![
        ("sentence", Json::string(short(&judged.sentence, 160))),
        ("class", Json::string(judged.class.as_str())),
        ("actor", Json::string(short(actor, MAX_ACTOR))),
        ("intent", Json::string(short(intent, 2000))),
        (
            "target",
            Json::object(vec![
                (
                    "role",
                    Json::string(short(
                        &judged.target_role.clone().unwrap_or_default(),
                        MAX_ROLE,
                    )),
                ),
                (
                    "name",
                    Json::string(short(
                        &judged.target_name.clone().unwrap_or_default(),
                        MAX_NAME,
                    )),
                ),
                (
                    "url",
                    Json::string(short(
                        &judged
                            .target_url
                            .clone()
                            .unwrap_or_else(|| judged.target.clone()),
                        MAX_URL,
                    )),
                ),
            ]),
        ),
        ("box", box_json(rect)),
        (
            "screenshot",
            screenshot.map(Metadata::to_json).unwrap_or(Json::Null),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hostile_target_name_stays_a_string_literal() {
        let script = overlay_script("button", "x'); alert(1); //\"\n\u{2028}");
        assert!(script.contains("\\u2028"), "line separator is escaped");
        assert!(!script.contains("x'); alert(1); //\"\n"));
        assert!(script.contains("Password hidden"));
        assert!(script.contains("display:flex!important"));
        assert!(script.contains("position:fixed!important"));
        assert!(script.contains("opacity:1!important"));
    }

    #[test]
    fn payload_has_the_target_and_the_screenshot_metadata() {
        let judged = super::super::classify::click(
            &{
                let mut page = super::super::page::Page {
                    url: Some("https://shop.example.com/item/42".to_string()),
                    fields_checked: true,
                    ..Default::default()
                };
                page.refs.insert(
                    "e1".to_string(),
                    super::super::page::Element {
                        role: "button".to_string(),
                        name: "Add to cart".to_string(),
                        url: None,
                        protected: false,
                    },
                );
                page
            },
            "e1",
        )
        .expect("click");
        let meta = Metadata {
            artifact_id: "shot-1-1".to_string(),
            sha256: "a".repeat(64),
            bytes: 100,
            width: 1280,
            height: 720,
            expires_at: "2027-01-04T12:00:00Z".to_string(),
        };
        let value = payload(
            "Research",
            "check the oak desk",
            &judged,
            Some((10.0, 20.0, 30.0, 40.0)),
            Some(&meta),
        );
        assert_eq!(
            value.get("sentence").and_then(Json::as_str),
            Some("Click \u{201c}Add to cart\u{201d} on shop.example.com")
        );
        assert_eq!(
            value
                .get("target")
                .and_then(|t| t.get("url"))
                .and_then(Json::as_str),
            Some("https://shop.example.com/item/42")
        );
        assert_eq!(
            value
                .get("screenshot")
                .and_then(|s| s.get("redacted"))
                .and_then(Json::as_bool),
            Some(true)
        );
        assert_eq!(value.get("actor").and_then(Json::as_str), Some("Research"));
    }
}
