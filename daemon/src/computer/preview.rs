//! The redacted approval picture and its payload. The page is a hostile
//! place: every page string is passed as a JSON string literal, never pasted
//! into script source, and the overlay is removed again after one screenshot.

use crate::json::Json;

use super::classify::Classified;
use super::screenshots::Metadata;

const PROTECTED_SELECTOR: &str = r#"input[type=password],input[autocomplete~="cc-number"],input[autocomplete~="cc-csc"],input[autocomplete~="cc-exp"],input[autocomplete="one-time-code"],input[autocomplete="current-password"],input[autocomplete="new-password"]"#;
pub const CLEANUP_SCRIPT: &str = "(() => { document.querySelectorAll('[data-hutch-preview]').forEach((e) => e.remove()); return {removed: true}; })()";

fn js_string(value: &str) -> String {
    let mut text = Json::string(value).to_string();
    for (raw, escaped) in [('\u{2028}', "\\u2028"), ('\u{2029}', "\\u2029")] {
        if text.contains(raw) {
            text = text.replace(raw, escaped);
        }
    }
    text
}

/// The script run through agent-browser's eval before the screenshot: it
/// blacks out secret fields with a "Password hidden" label and outlines the
/// target element. It returns the target element's viewport box.
const OVERLAY_TEMPLATE: &str = r#"(() => {
  const protectedSel = {protected};
  const role = {role};
  const wanted = {name};
  const clean = (text) => String(text || '').replace(/\s+/g, ' ').trim();
  const addBox = (rect, kind, label) => {
    if (!rect || rect.width <= 0 || rect.height <= 0) return;
    const node = document.createElement('div');
    node.setAttribute('data-hutch-preview', kind);
    const base = 'position:fixed!important;box-sizing:border-box!important;pointer-events:none!important;' +
      'display:block!important;visibility:visible!important;opacity:1!important;margin:0!important;padding:0!important;' +
      'transform:none!important;filter:none!important;clip-path:none!important;overflow:visible!important;' +
      'background:transparent!important;left:' + rect.x + 'px!important;top:' + rect.y + 'px!important;' +
      'width:' + rect.width + 'px!important;height:' + rect.height + 'px!important;';
    if (kind === 'redact') {
      node.style.cssText = base +
        'display:flex!important;align-items:center!important;justify-content:center!important;' +
        'background:#000!important;border:1px solid #d4d4d8!important;color:#fff!important;' +
        'font:12px sans-serif!important;text-align:center!important;white-space:nowrap!important;' +
        'text-shadow:none!important;z-index:2147483647!important;';
      node.textContent = label;
    } else {
      node.style.cssText = base +
        'border:2px solid #38bdf8!important;border-radius:3px!important;' +
        'box-shadow:none!important;z-index:2147483646!important;';
    }
    document.documentElement.appendChild(node);
  };
  for (const input of document.querySelectorAll(protectedSel)) {
    addBox(input.getBoundingClientRect(), 'redact', 'Password hidden');
  }
  const selectors = {
    button: 'button,[role=button],input[type=button],input[type=submit],input[type=reset]',
    link: 'a[href],[role=link]',
    textbox: 'input:not([type=hidden]),textarea,[role=textbox],[contenteditable="true"]',
    checkbox: 'input[type=checkbox],[role=checkbox]',
    combobox: 'select,[role=combobox]'
  };
  let box = null;
  const selector = selectors[role];
  if (selector && wanted) {
    const match = clean(wanted);
    const labelOf = (el) => clean(
      el.getAttribute('aria-label') ||
      (el.labels && el.labels[0] && el.labels[0].innerText) ||
      el.getAttribute('placeholder') ||
      el.innerText ||
      el.value ||
      el.getAttribute('title') ||
      ''
    );
    const el = Array.from(document.querySelectorAll(selector)).find((item) => labelOf(item) === match);
    if (el) {
      const rect = el.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) {
        addBox(rect, 'outline', '');
        box = {x: rect.x, y: rect.y, width: rect.width, height: rect.height};
      }
    }
  }
  return {box: box};
})()"#;

/// The script run through agent-browser's eval before the screenshot: it
/// blacks out secret fields with a "Password hidden" label and outlines the
/// target element. It returns the target element's viewport box.
pub fn overlay_script(role: &str, name: &str) -> String {
    OVERLAY_TEMPLATE
        .replace("{protected}", &js_string(PROTECTED_SELECTOR))
        .replace("{role}", &js_string(role))
        .replace("{name}", &js_string(name))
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
        ("sentence", Json::string(&judged.sentence)),
        ("class", Json::string(judged.class.as_str())),
        ("actor", Json::string(actor)),
        (
            "intent",
            Json::string(intent.chars().take(2000).collect::<String>()),
        ),
        (
            "target",
            Json::object(vec![
                (
                    "role",
                    Json::string(judged.target_role.clone().unwrap_or_default()),
                ),
                (
                    "name",
                    Json::string(judged.target_name.clone().unwrap_or_default()),
                ),
                (
                    "url",
                    Json::string(
                        judged
                            .target_url
                            .clone()
                            .unwrap_or_else(|| judged.target.clone()),
                    ),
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
