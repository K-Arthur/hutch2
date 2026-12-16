use std::collections::BTreeMap;

use hutch_policy::{ActionClass, Money};

use crate::json::Json;
use crate::store::{Total, aggregate_spend};

pub struct SpendBook {
    pub run: Money,
    pub day: Money,
    pub by_class: BTreeMap<ActionClass, Money>,
}

impl SpendBook {
    pub fn build(records: &[Json], run_id: &str, day: &str) -> Self {
        let aggregation = aggregate_spend(records);
        Self {
            run: money(&aggregation.run_total(run_id)),
            day: money(&aggregation.day_total(day)),
            by_class: aggregation
                .action_classes
                .into_iter()
                .map(|(class, total)| (class, money(&total)))
                .collect(),
        }
    }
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

    #[test]
    fn spend_book_matches_the_shared_aggregation_for_private_and_unknown_ticks() {
        let records = [
            Json::object(vec![
                ("run_id", Json::string("run-1")),
                ("type", Json::string("approval.requested")),
                (
                    "payload",
                    Json::object(vec![(
                        "action",
                        Json::object(vec![("class", Json::string("write"))]),
                    )]),
                ),
            ]),
            tick("run-1", "2026-12-12T00:00:00Z", Some(0.000000003)),
            private_tick(
                "private-1",
                "2026-12-12T00:00:01Z",
                Some(0.000000002),
                "alpha",
            ),
            tick("run-2", "2026-12-12T00:00:02Z", None),
        ];
        let shared = crate::store::aggregate_spend(&records);
        let book = SpendBook::build(&records, "private-1", "2026-12-12");
        assert_eq!(book.run.pico(), Some(2_000));
        assert_eq!(book.day.pico(), None);
        assert_eq!(book.by_class[&ActionClass::Write].pico(), Some(3_000));
        assert_eq!(book.by_class[&ActionClass::Other].pico(), None);
        assert_eq!(shared.run_total("private-1").pico_usd, 2_000);
        assert_eq!(
            shared.day_total("2026-12-12").known_subtotal_usd(),
            Some(0.000000005)
        );
        assert!(!shared.day_total("2026-12-12").pricing_available());
    }

    fn private_tick(run_id: &str, occurred_at: &str, computed: Option<f64>, bot: &str) -> Json {
        let mut record = tick(run_id, occurred_at, computed);
        if let Json::Object(entries) = &mut record
            && let Some((_, payload)) = entries.iter_mut().find(|(key, _)| key == "payload")
            && let Json::Object(payload) = payload
        {
            payload.push(("bot_id".to_string(), Json::string(bot)));
        }
        record
    }
}
