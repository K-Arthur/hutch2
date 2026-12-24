use crate::json::Json;
use crate::store::{Total, money_json};
use crate::versions::{EXPORT_SCHEMA, EXPORT_SCHEMA_VERSION};

#[derive(Clone, Copy, Debug, Default)]
pub struct Counts {
    pub runs: usize,
    pub events: usize,
    pub unmapped: usize,
}

impl Counts {
    pub fn records(&self) -> usize {
        self.events + self.unmapped
    }
}

pub fn build_json(
    session: &Json,
    runs: &[Json],
    counts: &Counts,
    cost: &Total,
    exported_at: &str,
    private_excluded: bool,
    warnings: &[String],
) -> Json {
    Json::object(vec![
        ("export_schema", Json::string(EXPORT_SCHEMA)),
        ("schema_version", Json::string(EXPORT_SCHEMA_VERSION)),
        ("exported_at", Json::string(exported_at)),
        (
            "generator",
            Json::object(vec![
                ("name", Json::string("hutch")),
                ("version", Json::string(env!("CARGO_PKG_VERSION"))),
            ]),
        ),
        (
            "filters",
            Json::object(vec![
                ("private_excluded", Json::from(private_excluded)),
                ("secrets_scrubbed", Json::from(true)),
                ("order", Json::string("session_run_order_then_store_seq")),
            ]),
        ),
        ("session", session.clone()),
        ("runs", Json::Array(runs.to_vec())),
        (
            "totals",
            Json::object(vec![
                ("runs", Json::from(counts.runs)),
                ("events", Json::from(counts.events)),
                ("unmapped", Json::from(counts.unmapped)),
                ("records", Json::from(counts.records())),
                ("cost", money_json(cost)),
            ]),
        ),
        (
            "warnings",
            Json::Array(warnings.iter().cloned().map(Json::String).collect()),
        ),
    ])
}
