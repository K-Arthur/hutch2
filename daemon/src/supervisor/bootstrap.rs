//! Construction helpers for the supervisor's coding stacks.
//!
//! Keeps `Supervisor::new` under the function length limit while building both
//! the legacy coding lane and the first-class coding workspace from the same
//! config, store, policy and proxy attribution.

use std::sync::Arc;

use crate::policy::PolicyGate;
use crate::provider::proxy::ProxyAttribution;
use crate::store::Store;

use super::{CodingLane, CodingSettings, SupervisorConfig};

pub(crate) fn coding_stack(
    config: &SupervisorConfig,
    store: &Arc<Store>,
    policy: &Arc<PolicyGate>,
    attribution: &Arc<ProxyAttribution>,
    proxy_base: String,
) -> (Arc<CodingLane>, Arc<crate::coding::CodingWorkspace>) {
    let settings = CodingSettings {
        binary: config.coding_binary.clone(),
        start_timeout: config.coding_start_timeout,
        turn_timeout: config.coding_turn_timeout,
        teardown_timeout: config.coding_teardown_timeout,
    };
    let lane = Arc::new(CodingLane::new(
        Arc::clone(store),
        Arc::clone(policy),
        Arc::clone(attribution),
        proxy_base.clone(),
        config.app_data.clone(),
        settings,
    ));
    let credentials = config.credential_store.clone().unwrap_or_else(|| {
        Arc::new(crate::provider::SystemCredentials::for_app_data(
            &config.app_data,
        ))
    });
    let settings = crate::coding::CodingServiceSettings {
        opencode_binary: config.coding_binary.clone(),
        start_timeout: config.coding_start_timeout,
        turn_timeout: config.coding_turn_timeout,
        teardown_timeout: config.coding_teardown_timeout,
        ..crate::coding::CodingServiceSettings::default()
    };
    let workspace = crate::coding::CodingWorkspace::new(
        config.app_data.clone(),
        Arc::clone(store),
        Arc::clone(policy),
        Arc::clone(attribution),
        proxy_base,
        credentials,
        settings,
    );
    (lane, workspace)
}
