use crate::json::Json;

pub(super) fn event(kind: &str, subject: &str, status: &str, detail: Option<&str>) -> Json {
    Json::object(vec![
        ("kind", Json::string(kind)),
        ("subject", Json::string(subject)),
        ("status", Json::string(status)),
        ("detail", Json::from(detail.map(str::to_string))),
    ])
}

pub(super) fn event_with_seq(
    kind: &str,
    subject: &str,
    status: &str,
    detail: Option<&str>,
    store_seq: u64,
) -> Json {
    let mut entries = match event(kind, subject, status, detail) {
        Json::Object(entries) => entries,
        _ => Vec::new(),
    };
    entries.push(("store_seq".to_string(), Json::from(store_seq)));
    Json::Object(entries)
}
