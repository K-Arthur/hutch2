use crate::json::Json;
use crate::store::Store;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunType {
    Interactive,
    Coding,
    Scheduled,
    EventTriggered,
    WatcherWoken,
    Channel,
}

impl RunType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Interactive => "interactive",
            Self::Coding => "coding",
            Self::Scheduled => "scheduled",
            Self::EventTriggered => "event_triggered",
            Self::WatcherWoken => "watcher_woken",
            Self::Channel => "channel",
        }
    }
}

/// Classifies a run from its own transcript records. A private run is refused
/// before this is called because private runs have no transcript records.
pub fn classify(records: &[Json], run_id: &str) -> RunType {
    let own = || {
        records
            .iter()
            .filter(move |record| record.get("run_id").and_then(Json::as_str) == Some(run_id))
    };
    if own().any(is_coding) {
        return RunType::Coding;
    }
    if own().any(is_watcher) {
        return RunType::WatcherWoken;
    }
    if own().any(is_trigger) {
        return RunType::EventTriggered;
    }
    if own().any(is_schedule) {
        return RunType::Scheduled;
    }
    if own().any(is_channel) {
        return RunType::Channel;
    }
    own().find_map(started_ref).unwrap_or(RunType::Interactive)
}

pub fn classify_stored(store: &Store, run_id: &str) -> Result<RunType, String> {
    let records = store.records().map_err(|error| error.to_string())?;
    Ok(classify(&records, run_id))
}

fn is_coding(record: &Json) -> bool {
    unmapped(record, "hutch:coding")
        && record.pointer("raw", "binding_kind").as_deref() == Some("coding_run_binding")
}

fn is_watcher(record: &Json) -> bool {
    unmapped(record, "hutch:scheduler")
        && record.pointer("raw", "trigger_kind").as_deref() == Some("watch")
}

fn is_trigger(record: &Json) -> bool {
    unmapped(record, "hutch:scheduler")
        && record
            .pointer("raw", "trigger_kind")
            .is_some_and(|kind| !kind.is_empty() && kind != "watch")
}

fn is_schedule(record: &Json) -> bool {
    unmapped(record, "hutch:scheduler")
        && (record.pointer("raw", "schedule").is_some()
            || record
                .get("reason")
                .and_then(Json::as_str)
                .is_some_and(|reason| reason.contains("schedule")))
}

fn is_channel(record: &Json) -> bool {
    unmapped(record, "hutch:channel")
        && record.get("reason").and_then(Json::as_str) == Some("channel message")
}

fn started_ref(record: &Json) -> Option<RunType> {
    if record.get("type").and_then(Json::as_str) != Some("run.started") {
        return None;
    }
    let source = record.get("source")?;
    let kind = source.get("kind").and_then(Json::as_str).unwrap_or("");
    let reference = source.get("ref").and_then(Json::as_str).unwrap_or("");
    if kind == "acp" && reference == "opencode" {
        return Some(RunType::Coding);
    }
    if reference.starts_with("channel:") {
        return Some(RunType::Channel);
    }
    if reference.starts_with("trigger:watch:") {
        return Some(RunType::WatcherWoken);
    }
    if reference.starts_with("trigger:") {
        return Some(RunType::EventTriggered);
    }
    if reference.starts_with("schedule:") {
        return Some(RunType::Scheduled);
    }
    Some(RunType::Interactive)
}

fn unmapped(record: &Json, source: &str) -> bool {
    record.get("record_kind").and_then(Json::as_str) == Some("unmapped")
        && record.get("source").and_then(Json::as_str) == Some(source)
}

trait Pointer {
    fn pointer(&self, parent: &str, key: &str) -> Option<String>;
}

impl Pointer for Json {
    fn pointer(&self, parent: &str, key: &str) -> Option<String> {
        self.get(parent)?.get(key)?.as_str().map(str::to_string)
    }
}
