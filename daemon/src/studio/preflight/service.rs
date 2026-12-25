//! Service entry point: load the item, gather account and staging state.

use crate::json::Json;

use super::super::util::{RouteError, not_found};
use super::super::{StudioService, accounts, model, staging, store};
use super::{AccountHealth, Env, compute};

impl StudioService {
    /// Pre-flight rows for one stored item. Read-only: no state, no network.
    pub fn preflight_item(&self, plan_id: &str, item_id: &str) -> Result<Json, RouteError> {
        let plan = store::load_plan(&self.app_data, plan_id)?;
        let item = model::find_item(&plan, item_id)
            .ok_or_else(|| not_found("item_not_found", format!("item {item_id} does not exist")))?;
        let violations = self.collect_violations(item);
        let env = Env {
            account: self.account_health(item)?,
            staging_ready: staging::is_ready(self),
        };
        let mut report = compute(item, &violations, &env);
        crate::studio::util::set(&mut report, "item_id", Json::string(item_id));
        Ok(report)
    }

    fn account_health(&self, item: &Json) -> Result<AccountHealth, RouteError> {
        let mode = item
            .get("publish_mode")
            .and_then(Json::as_str)
            .unwrap_or("dry_run");
        if !matches!(mode, "direct" | "inbox") {
            return Ok(AccountHealth::NotNeeded);
        }
        let Some(account_id) = item.get("account_id").and_then(Json::as_str) else {
            return Ok(AccountHealth::Missing);
        };
        let views = accounts::list_accounts(self)?;
        let found = views
            .iter()
            .find(|view| view.get("account_id").and_then(Json::as_str) == Some(account_id));
        let state = found
            .and_then(|view| view.get("expiry_state"))
            .and_then(Json::as_str);
        Ok(match state {
            None => AccountHealth::Missing,
            Some("valid") => AccountHealth::Connected,
            Some("expiring") => AccountHealth::Expiring,
            Some("expired") => AccountHealth::Expired,
            Some(_) => AccountHealth::ReauthRequired,
        })
    }
}
