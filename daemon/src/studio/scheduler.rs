//! Routines integration for Creator Studio: due dispatch, missed-schedule
//! policy, retry backoff and stale-publishing reconciliation. Called from the
//! existing scheduler tick; there is no separate polling thread.

use std::time::Duration;

use crate::json::Json;
use crate::studio::util::parse_utc;
use crate::studio::{StudioService, accounts, model, publish, store};

const TICK_CAP: Duration = Duration::from_secs(1);

impl StudioService {
    /// Process every due social post, retry, stale publishing state and
    /// expiring account token. Returns a JSON report for the scheduler tick.
    pub fn process_due(&self, now: &str) -> Result<Json, String> {
        let _guard = self.lock_ops();
        let now_epoch = parse_utc(now).map_err(|error| format!("studio clock: {error}"))?;
        let mut events = accounts::refresh_due_accounts(self, now_epoch);
        let summaries =
            store::list_plan_summaries(&self.app_data).map_err(|(_, _, message)| message)?;
        for summary in summaries {
            let Some(plan_id) = summary.get("plan_id").and_then(Json::as_str) else {
                continue;
            };
            let Ok(mut plan) = store::load_plan(&self.app_data, plan_id) else {
                continue;
            };
            let item_ids: Vec<String> = plan
                .get("items")
                .and_then(Json::as_array)
                .into_iter()
                .flatten()
                .filter_map(|item| {
                    item.get("item_id")
                        .and_then(Json::as_str)
                        .map(str::to_string)
                })
                .collect();
            for item_id in item_ids {
                if let Some(event) = self.process_item(&mut plan, &item_id, now, now_epoch) {
                    events.push(event);
                }
            }
        }
        Ok(Json::object(vec![
            ("evaluated_at", Json::string(now)),
            ("events", Json::Array(events)),
        ]))
    }

    /// Sleep duration for the scheduler loop: no longer than the next studio
    /// slot (capped at the existing 1 s base tick).
    pub fn next_wake_delay(&self, now_epoch: i64) -> Duration {
        self.time_until_next_due(now_epoch)
            .map(|delay| delay.min(TICK_CAP))
            .unwrap_or(TICK_CAP)
    }

    fn process_item(
        &self,
        plan: &mut Json,
        item_id: &str,
        now: &str,
        now_epoch: i64,
    ) -> Option<Json> {
        let item = model::find_item(plan, item_id)?.clone();
        match model::item_state(&item) {
            "scheduled" => self.process_scheduled(plan, &item, now, now_epoch),
            "failed" => self.process_retry(plan, &item, now, now_epoch),
            "publishing" => self.process_stale_publishing(plan, &item, now, now_epoch),
            _ => None,
        }
    }

    fn process_scheduled(
        &self,
        plan: &mut Json,
        item: &Json,
        now: &str,
        now_epoch: i64,
    ) -> Option<Json> {
        let item_id = item.get("item_id").and_then(Json::as_str)?.to_string();
        let slot = item
            .get("scheduled_for")
            .and_then(Json::as_str)
            .and_then(|value| parse_utc(value).ok())?;
        if slot > now_epoch {
            return None;
        }
        let overdue = now_epoch - slot;
        let approved =
            model::approval_bound(item) || publish::auto_publish_matches(plan, item, now);
        if !approved {
            return Some(self.mark_missed(
                plan,
                &item_id,
                now,
                "missed_unapproved",
                "slot arrived without an approval bound to the content hash",
            ));
        }
        let policy = plan.get("schedule_policy").cloned().unwrap_or(Json::Null);
        let mode = policy
            .get("missed")
            .and_then(Json::as_str)
            .unwrap_or("prompt");
        let grace = policy
            .get("grace_seconds")
            .and_then(Json::as_u64)
            .unwrap_or(900);
        let lateness = policy
            .get("normal_lateness_seconds")
            .and_then(Json::as_u64)
            .unwrap_or(60);
        let allowed =
            overdue <= lateness as i64 || (mode == "grace_window" && overdue <= grace as i64);
        if !allowed {
            return Some(self.mark_missed(
                plan,
                &item_id,
                now,
                "missed_schedule",
                "slot passed while Hutch was away; confirm or reschedule",
            ));
        }
        Some(self.dispatch_and_report(plan, &item_id, now, now_epoch))
    }

    fn process_retry(
        &self,
        plan: &mut Json,
        item: &Json,
        now: &str,
        now_epoch: i64,
    ) -> Option<Json> {
        let provider = item.get("provider")?;
        let retryable = provider
            .get("last_error")
            .and_then(|error| error.get("retryable"))
            .and_then(Json::as_bool)
            .unwrap_or(false);
        if !retryable {
            return None;
        }
        let due = provider
            .get("next_attempt_at")
            .and_then(Json::as_str)
            .and_then(|value| parse_utc(value).ok())?;
        if due > now_epoch {
            return None;
        }
        let item_id = item.get("item_id").and_then(Json::as_str)?.to_string();
        if !(model::approval_bound(item) || publish::auto_publish_matches(plan, item, now)) {
            return Some(self.mark_missed(
                plan,
                &item_id,
                now,
                "approval_required",
                "retry blocked because approval is no longer valid",
            ));
        }
        Some(self.dispatch_and_report(plan, &item_id, now, now_epoch))
    }

    fn process_stale_publishing(
        &self,
        plan: &mut Json,
        item: &Json,
        now: &str,
        now_epoch: i64,
    ) -> Option<Json> {
        let item_id = item.get("item_id").and_then(Json::as_str)?.to_string();
        if !(model::approval_bound(item) || publish::auto_publish_matches(plan, item, now)) {
            return Some(self.mark_missed(
                plan,
                &item_id,
                now,
                "approval_required",
                "publishing was interrupted and approval is no longer valid",
            ));
        }
        Some(self.dispatch_and_report(plan, &item_id, now, now_epoch))
    }

    fn dispatch_and_report(
        &self,
        plan: &mut Json,
        item_id: &str,
        now: &str,
        now_epoch: i64,
    ) -> Json {
        let plan_id = plan
            .get("plan_id")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        match self.publish_item_locked(&plan_id, item_id, now, now_epoch) {
            Ok(result) => Json::object(vec![
                ("kind", Json::string("studio")),
                ("plan_id", Json::string(&plan_id)),
                ("item_id", Json::string(item_id)),
                (
                    "status",
                    Json::string(
                        result
                            .get("state")
                            .and_then(Json::as_str)
                            .unwrap_or("published"),
                    ),
                ),
            ]),
            Err((_, code, message)) => Json::object(vec![
                ("kind", Json::string("studio")),
                ("plan_id", Json::string(&plan_id)),
                ("item_id", Json::string(item_id)),
                ("status", Json::string("failed")),
                ("code", Json::string(code)),
                ("detail", Json::string(self.scrub_text(&message))),
            ]),
        }
    }

    fn mark_missed(
        &self,
        plan: &mut Json,
        item_id: &str,
        now: &str,
        code: &str,
        message: &str,
    ) -> Json {
        let Some(item) = model::find_item_mut(plan, item_id) else {
            return Json::Null;
        };
        model::set_state(item, "missed");
        if let Some(provider) = item.get_mut("provider") {
            crate::studio::util::set(provider, "needs_confirmation", Json::from(true));
            crate::studio::util::set(provider, "missed_at", Json::string(now));
            crate::studio::util::set(provider, "next_attempt_at", Json::Null);
            crate::studio::util::set(
                provider,
                "last_error",
                Json::object(vec![
                    ("code", Json::string(code)),
                    ("kind", Json::string("missed")),
                    ("message", Json::string(message)),
                    ("retryable", Json::from(false)),
                ]),
            );
        }
        crate::studio::util::set(item, "updated_at", Json::string(now));
        let plan_id = plan
            .get("plan_id")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        model::update_plan_timestamp(plan, now);
        if let Err((_, _, error)) = store::save_plan(&self.app_data, plan) {
            self.log(&format!("studio missed save failed: {error}"));
        }
        let _ = store::record_event(
            &self.store,
            &plan_id,
            item_id,
            "missed",
            Json::object(vec![
                ("code", Json::string(code)),
                ("message", Json::string(message)),
            ]),
        );
        self.notify_changed();
        Json::object(vec![
            ("kind", Json::string("studio")),
            ("plan_id", Json::string(&plan_id)),
            ("item_id", Json::string(item_id)),
            ("status", Json::string("missed")),
            ("code", Json::string(code)),
        ])
    }
}
