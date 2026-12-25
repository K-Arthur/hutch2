//! Orchestration for pluggable generative video jobs on `StudioService`:
//! provider setup, upfront cost estimation, 480p fast-draft gate, promotion
//! to 720p/1080p, job lookup and cancellation.

mod exec;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::json::Json;
use crate::studio::util::{RouteError, bad_request, conflict, optional_bool, optional_string, set};
use crate::studio::{StudioService, lock};

use super::guard::{check_spend_caps, enforce_draft_gate, spend_summary_json};
use super::parse::parse_request;
use super::runner::{PollClock, PollPolicy, SystemPollClock};
use super::types::{VideoGenResolution, VideoGenStage};
use super::{list_adapters_json, select_adapter, store};

pub struct VideoGenManager {
    active: Mutex<HashMap<String, Arc<AtomicBool>>>,
    pub(crate) clock: Arc<dyn PollClock>,
    pub(crate) policy: PollPolicy,
}

impl VideoGenManager {
    pub fn new() -> Self {
        Self {
            active: Mutex::new(HashMap::new()),
            clock: Arc::new(SystemPollClock),
            policy: PollPolicy::default(),
        }
    }

    pub fn with_clock_and_policy(clock: Arc<dyn PollClock>, policy: PollPolicy) -> Self {
        Self {
            active: Mutex::new(HashMap::new()),
            clock,
            policy,
        }
    }

    pub(crate) fn register(&self, job_id: &str, cancel: Arc<AtomicBool>) {
        lock(&self.active).insert(job_id.to_string(), cancel);
    }

    pub(crate) fn finish(&self, job_id: &str) {
        lock(&self.active).remove(job_id);
    }

    pub(crate) fn cancel(&self, job_id: &str) -> bool {
        if let Some(flag) = lock(&self.active).get(job_id) {
            flag.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    }
}

impl Default for VideoGenManager {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for VideoGenManager {
    fn drop(&mut self) {
        for flag in lock(&self.active).values() {
            flag.store(true, Ordering::SeqCst);
        }
    }
}

impl StudioService {
    pub fn videogen_list_adapters(&self) -> Json {
        list_adapters_json(&self.app_data, self.credentials.as_ref())
    }

    pub fn videogen_configure_provider(&self, body: &Json) -> Result<Json, RouteError> {
        let adapter_id = body.get("adapter").and_then(Json::as_str).unwrap_or("");
        if !matches!(adapter_id, "xai" | "meta_muse" | "local") {
            return Err(bad_request(
                "invalid_adapter",
                "adapter must be xai, meta_muse or local",
            ));
        }
        let default_ref = format!("keychain:hutch/videogen/{adapter_id}");
        let credential_ref =
            optional_string(body, "credential_ref", "provider")?.unwrap_or(default_ref);
        if let Some(api_key) = optional_string(body, "api_key", "provider")?
            && !api_key.is_empty()
        {
            if credential_ref.starts_with("env:") {
                return Err(bad_request(
                    "invalid_credential_ref",
                    "cannot write api_key to an env: reference",
                ));
            }
            self.credentials
                .videogen_key_store(&credential_ref, &api_key)
                .map_err(|err| (400, "credential_store_failed".to_string(), err))?;
        }
        let base_url = optional_string(body, "base_url", "provider")?;
        upsert_provider_doc(&self.app_data, adapter_id, &credential_ref, base_url)?;
        Ok(Json::object(vec![
            ("adapter", Json::string(adapter_id)),
            ("credential_ref", Json::string(&credential_ref)),
            ("configured", Json::from(true)),
        ]))
    }

    pub fn videogen_estimate(&self, body: &Json) -> Result<Json, RouteError> {
        let req = parse_request(body, VideoGenStage::Draft, &self.app_data)?;
        let adapter =
            select_adapter(&req.adapter, &self.app_data).map_err(|e| e.to_route_error())?;
        let estimate = adapter
            .estimate_cost(&req)
            .map_err(|e| e.to_route_error())?;
        let run_id = optional_string(body, "run_id", "videogen")?
            .unwrap_or_else(|| "studio_videogen".to_string());
        let now = crate::time::now_rfc3339();
        let policy = self.policy.files();
        let cap_err = check_spend_caps(&self.store, &policy.config, &run_id, &now, &estimate).err();
        let confirmed = optional_bool(body, "confirmed", "videogen")?.unwrap_or(false);
        let gate_err = enforce_draft_gate(&req, confirmed).err();
        Ok(Json::object(vec![
            ("estimate", estimate.to_json()),
            ("stage", Json::string(req.stage.as_str())),
            ("resolution", Json::string(req.resolution.as_str())),
            ("duration_s", Json::from(req.duration_s)),
            ("requires_confirmation", Json::from(gate_err.is_some())),
            ("spend_allowed", Json::from(cap_err.is_none())),
            (
                "spend_error",
                cap_err
                    .map(|e| Json::string(e.message))
                    .unwrap_or(Json::Null),
            ),
            (
                "spend",
                spend_summary_json(&self.store, &policy.config, &run_id, &now),
            ),
        ]))
    }

    pub fn videogen_submit_draft(&self, body: &Json) -> Result<Json, RouteError> {
        let confirmed = optional_bool(body, "confirmed", "videogen")?.unwrap_or(false);
        let run_id = optional_string(body, "run_id", "videogen")?
            .unwrap_or_else(|| "studio_videogen".to_string());
        let req = parse_request(body, VideoGenStage::Draft, &self.app_data)?;
        self.execute_videogen(req, confirmed, None, &run_id)
    }

    pub fn videogen_promote_job(
        &self,
        draft_job_id: &str,
        body: &Json,
    ) -> Result<Json, RouteError> {
        let confirmed = optional_bool(body, "confirmed", "videogen")?.unwrap_or(false);
        if !confirmed {
            return Err(conflict(
                "confirmation_required",
                "promoting a 480p draft to 720p/1080p requires confirmed: true",
            ));
        }
        let draft = store::load_job(&self.app_data, draft_job_id)?;
        let resolution = match optional_string(body, "resolution", "videogen")? {
            Some(raw) => VideoGenResolution::parse(&raw).ok_or_else(|| {
                bad_request("invalid_resolution", format!("unknown resolution {raw}"))
            })?,
            None => VideoGenResolution::P1080,
        };
        let req_json = draft
            .get("request")
            .ok_or_else(|| conflict("videogen_job_invalid", "draft job has no stored request"))?;
        let mut req = parse_request(req_json, VideoGenStage::Final, &self.app_data)?;
        req.stage = VideoGenStage::Final;
        req.resolution = resolution;
        if let Some(duration) = body.get("duration_s").and_then(Json::as_u64) {
            req.duration_s = duration.clamp(1, 30);
        }
        let adapter =
            select_adapter(&req.adapter, &self.app_data).map_err(|e| e.to_route_error())?;
        if body.get("model").and_then(Json::as_str).is_none() {
            req.model = adapter.default_model(VideoGenStage::Final).to_string();
        }
        if let Some(seed) = draft
            .get("provenance")
            .and_then(|p| p.get("seed"))
            .and_then(Json::as_u64)
        {
            req.continuity.seed = Some(seed);
        }
        let run_id = optional_string(body, "run_id", "videogen")?
            .unwrap_or_else(|| "studio_videogen".to_string());
        self.execute_videogen(req, true, Some(draft_job_id.to_string()), &run_id)
    }

    pub fn videogen_get_job(&self, job_id: &str) -> Result<Json, RouteError> {
        store::load_job(&self.app_data, job_id)
    }

    pub fn videogen_list_jobs(&self) -> Result<Json, RouteError> {
        store::list_jobs(&self.app_data).map(Json::Array)
    }

    pub fn videogen_cancel_job(&self, job_id: &str) -> Result<Json, RouteError> {
        let mut job = store::load_job(&self.app_data, job_id)?;
        let _active = self.videogen.cancel(job_id);
        set(&mut job, "state", Json::string("cancelled"));
        set(
            &mut job,
            "updated_at",
            Json::string(crate::time::now_rfc3339()),
        );
        store::save_job(&self.app_data, &job)?;
        Ok(job)
    }
}

fn upsert_provider_doc(
    app_data: &std::path::Path,
    adapter_id: &str,
    credential_ref: &str,
    base_url: Option<String>,
) -> Result<(), RouteError> {
    let mut doc = store::load_providers(app_data);
    let mut entry = vec![("credential_ref".to_string(), Json::string(credential_ref))];
    if let Some(url) = base_url {
        entry.push(("base_url".to_string(), Json::string(url)));
    }
    if let Json::Object(ref mut root) = doc {
        if let Some((_, Json::Object(providers))) = root.iter_mut().find(|(k, _)| k == "providers")
        {
            providers.retain(|(k, _)| k != adapter_id);
            providers.push((adapter_id.to_string(), Json::Object(entry)));
        } else {
            root.push((
                "providers".to_string(),
                Json::Object(vec![(adapter_id.to_string(), Json::Object(entry))]),
            ));
        }
    }
    store::save_providers(app_data, &doc)
}
