use std::collections::{BTreeMap, HashMap};

use hutch_policy::{ActionClass, Money};

use crate::json::Json;
use crate::store::{Total, run_total, usd_to_pico};

pub struct SpendBook {
    pub run: Money,
    pub day: Money,
    pub by_class: BTreeMap<ActionClass, Money>,
}

impl SpendBook {
    pub fn build(records: &[Json], run_id: &str, day: &str) -> Self {
        let mut current_class: HashMap<String, ActionClass> = HashMap::new();
        let mut day_total = Total::new();
        let mut classes: BTreeMap<ActionClass, Total> = ActionClass::ALL
            .into_iter()
            .map(|class| (class, Total::new()))
            .collect();
        for record in records {
            match record.get("type").and_then(Json::as_str) {
                Some("approval.requested") => track_class(record, &mut current_class),
                Some("budget.tick") => {
                    let Some(cost) = record
                        .get("payload")
                        .and_then(|payload| payload.get("cost"))
                    else {
                        continue;
                    };
                    if record
                        .get("occurred_at")
                        .and_then(Json::as_str)
                        .is_some_and(|timestamp| timestamp.starts_with(day))
                    {
                        day_total = add_cost(day_total, cost);
                    }
                    let class = record
                        .get("run_id")
                        .and_then(Json::as_str)
                        .and_then(|run| current_class.get(run))
                        .copied()
                        .unwrap_or(ActionClass::Other);
                    let total = classes.get(&class).copied().unwrap_or_else(Total::new);
                    classes.insert(class, add_cost(total, cost));
                }
                _ => {}
            }
        }
        Self {
            run: money(&run_total(records, run_id)),
            day: money(&day_total),
            by_class: classes
                .into_iter()
                .map(|(class, total)| (class, money(&total)))
                .collect(),
        }
    }
}

fn track_class(record: &Json, current: &mut HashMap<String, ActionClass>) {
    let Some(run_id) = record.get("run_id").and_then(Json::as_str) else {
        return;
    };
    let Some(class) = record
        .get("payload")
        .and_then(|payload| payload.get("action"))
        .and_then(|action| action.get("class"))
        .and_then(Json::as_str)
        .and_then(ActionClass::parse)
    else {
        return;
    };
    current.insert(run_id.to_string(), class);
}

fn add_cost(total: Total, cost: &Json) -> Total {
    total.added(
        cost.get("computed_usd")
            .and_then(Json::as_f64)
            .map(usd_to_pico)
            .unwrap_or(0),
        cost.get("priced_tokens")
            .and_then(Json::as_u64)
            .unwrap_or(0),
        cost.get("unpriced_tokens")
            .and_then(Json::as_u64)
            .unwrap_or(0),
        cost.get("pricing_available")
            .and_then(Json::as_bool)
            .unwrap_or(false),
    )
}

fn money(total: &Total) -> Money {
    if total.ticks == 0 {
        return Money::hutch(0.0);
    }
    match total.spent_usd() {
        Some(amount) => Money::hutch(amount),
        None => Money::unknown(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tick(run_id: &str, occurred_at: &str, computed: Option<f64>) -> Json {
        Json::object(vec![
            ("run_id", Json::string(run_id)),
            ("type", Json::string("budget.tick")),
            ("occurred_at", Json::string(occurred_at)),
            (
                "payload",
                Json::object(vec![(
                    "cost",
                    Json::object(vec![
                        (
                            "computed_usd",
                            match computed {
                                Some(value) => Json::from(value),
                                None => Json::Null,
                            },
                        ),
                        (
                            "priced_tokens",
                            Json::from(if computed.is_some() { 100 } else { 0 }),
                        ),
                        (
                            "unpriced_tokens",
                            Json::from(if computed.is_some() { 0 } else { 100 }),
                        ),
                        ("pricing_available", Json::from(computed.is_some())),
                    ]),
                )]),
            ),
        ])
    }

    #[test]
    fn no_ticks_is_a_known_zero() {
        let book = SpendBook::build(&[], "run-1", "2026-12-12");
        assert_eq!(book.run.pico(), Some(0));
        assert_eq!(book.day.pico(), Some(0));
    }

    #[test]
    fn an_unpriced_tick_is_unknown_never_zero() {
        let records = [tick("run-1", "2026-12-12T00:00:00Z", None)];
        let book = SpendBook::build(&records, "run-1", "2026-12-12");
        assert_eq!(book.run.pico(), None);
        assert_eq!(book.day.pico(), None);
    }

    #[test]
    fn a_priced_tick_reaches_the_run_and_class_rollups() {
        let records = [
            Json::object(vec![
                ("run_id", Json::string("run-1")),
                ("type", Json::string("approval.requested")),
                (
                    "payload",
                    Json::object(vec![(
                        "action",
                        Json::object(vec![("class", Json::string("pay"))]),
                    )]),
                ),
            ]),
            tick("run-1", "2026-12-12T00:00:00Z", Some(0.000001)),
        ];
        let book = SpendBook::build(&records, "run-1", "2026-12-12");
        assert!(book.run.pico().is_some());
        assert!(book.day.pico().is_some());
        assert!(book.by_class[&ActionClass::Pay].pico().is_some());
        assert_eq!(book.by_class[&ActionClass::Other].pico(), Some(0));
    }
}
