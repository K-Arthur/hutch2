//! Execution helpers for remote generative video runs and cache hits.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::json::Json;
use crate::studio::StudioService;
use crate::studio::util::{RouteError, next_id, set};

use crate::studio::videogen::guard::{
    check_spend_caps, enforce_draft_gate, enforce_hard_no, record_videogen_spend,
};
use crate::studio::videogen::runner::{
    ActiveJobGuard, CompletedRemote, cache_entry_dir, cache_key, lookup_cache, run_poll_loop,
    write_cache_meta,
};
use crate::studio::videogen::types::{
    GeneratedAsset, SyntheticProvenance, VideoGenError, VideoGenErrorKind, VideoGenEstimate,
    VideoGenRequest,
};
use crate::studio::videogen::{VideoGenAdapter, select_adapter, store};

impl StudioService {
    pub(super) fn execute_videogen(
        &self,
        req: VideoGenRequest,
        confirmed: bool,
        draft_job_id: Option<String>,
        run_id: &str,
    ) -> Result<Json, RouteError> {
        enforce_draft_gate(&req, confirmed).map_err(|e| e.to_route_error())?;
        enforce_hard_no(&self.app_data, &self.workspace, &req).map_err(|e| e.to_route_error())?;
        let adapter =
            select_adapter(&req.adapter, &self.app_data).map_err(|e| e.to_route_error())?;
        let estimate = adapter
            .estimate_cost(&req)
            .map_err(|e| e.to_route_error())?;
        let key = cache_key(&req);
        if let Some((asset, meta)) = lookup_cache(&self.app_data, &key) {
            return self.store_cached_job(req, estimate, key, asset, meta, draft_job_id);
        }
        let now = crate::time::now_rfc3339();
        let policy = self.policy.files();
        check_spend_caps(&self.store, &policy.config, run_id, &now, &estimate)
            .map_err(|e| e.to_route_error())?;
        let api_key = self.resolve_videogen_key(&req.adapter)?;
        let job_id = next_id("vgen");
        let cancel_flag = Arc::new(AtomicBool::new(false));
        self.videogen.register(&job_id, Arc::clone(&cancel_flag));
        let ctx = RunParams {
            adapter: adapter.as_ref(),
            req: &req,
            estimate: &estimate,
            cache_id: &key,
            job_id: &job_id,
            draft_job_id,
            api_key,
            cancel_flag,
            run_id,
            now: &now,
        };
        let result = self.run_remote_job(ctx);
        self.videogen.finish(&job_id);
        result.map_err(|e| e.to_route_error())
    }

    fn run_remote_job(&self, p: RunParams<'_>) -> Result<Json, VideoGenError> {
        let handle = p.adapter.submit(
            p.req,
            p.job_id,
            p.api_key.as_deref(),
            self.transport.as_ref(),
        )?;
        let _ = record_videogen_spend(&self.store, p.run_id, p.job_id, p.estimate, p.now);
        let handle_json = handle.to_json();
        let mut guard = ActiveJobGuard::new(
            p.adapter,
            handle,
            p.api_key.clone(),
            Arc::clone(&self.transport),
            Arc::clone(&p.cancel_flag),
        );
        let completed = run_poll_loop(
            &mut guard,
            &self.videogen.policy,
            self.videogen.clock.as_ref(),
            |state, pct, polls, rate_limits| {
                save_progress(
                    &self.app_data,
                    p.job_id,
                    p.req,
                    p.estimate,
                    &handle_json,
                    state,
                    pct,
                    polls,
                    rate_limits,
                    p.now,
                );
            },
        )?;
        let dest = cache_entry_dir(&self.app_data, p.cache_id).join("clip.mp4");
        let asset = p.adapter.download(
            &completed.download_url,
            &dest,
            completed.sha256.as_deref(),
            self.videogen.policy.max_download_bytes,
            p.api_key.as_deref(),
            self.transport.as_ref(),
        )?;
        self.finalize_completed_job(&p, &completed, &asset)
    }

    fn finalize_completed_job(
        &self,
        p: &RunParams<'_>,
        completed: &CompletedRemote,
        asset: &GeneratedAsset,
    ) -> Result<Json, VideoGenError> {
        let done_at = crate::time::now_rfc3339();
        let provenance = SyntheticProvenance::from_request(
            p.req,
            p.draft_job_id.clone(),
            completed.seed,
            done_at.clone(),
        );
        let (dw, dh) = p.req.resolution.dims_for_aspect(&p.req.aspect_ratio);
        let width = completed.width.unwrap_or(dw);
        let height = completed.height.unwrap_or(dh);
        let duration_s = completed.duration_s.unwrap_or(p.req.duration_s as f64);
        let meta = Json::object(vec![
            ("sha256", Json::string(&asset.sha256)),
            ("width", Json::from(width)),
            ("height", Json::from(height)),
            ("duration_s", Json::from(duration_s)),
            ("provenance", provenance.to_json()),
        ]);
        write_cache_meta(&self.app_data, p.cache_id, &meta)?;
        let job = build_completed_job(
            p.job_id,
            p.cache_id,
            false,
            asset,
            (width, height, duration_s),
            (completed.polls, completed.rate_limited_count),
            p.req,
            p.estimate,
            provenance.to_json(),
            p.now,
            &done_at,
        );
        store::save_job(&self.app_data, &job).map_err(|(_, code, msg)| {
            VideoGenError::new(VideoGenErrorKind::Transient, &code, msg)
        })?;
        Ok(job)
    }

    fn store_cached_job(
        &self,
        req: VideoGenRequest,
        estimate: VideoGenEstimate,
        cache_id: String,
        asset: GeneratedAsset,
        meta: Json,
        draft_job_id: Option<String>,
    ) -> Result<Json, RouteError> {
        let job_id = next_id("vgen");
        let now = crate::time::now_rfc3339();
        let (dw, dh) = req.resolution.dims_for_aspect(&req.aspect_ratio);
        let width = meta.get("width").and_then(Json::as_u32).unwrap_or(dw);
        let height = meta.get("height").and_then(Json::as_u32).unwrap_or(dh);
        let duration_s = meta
            .get("duration_s")
            .and_then(Json::as_f64)
            .unwrap_or(req.duration_s as f64);
        let provenance = meta.get("provenance").cloned().unwrap_or_else(|| {
            SyntheticProvenance::from_request(&req, draft_job_id, None, now.clone()).to_json()
        });
        let job = build_completed_job(
            &job_id,
            &cache_id,
            true,
            &asset,
            (width, height, duration_s),
            (0, 0),
            &req,
            &estimate,
            provenance,
            &now,
            &now,
        );
        store::save_job(&self.app_data, &job)?;
        Ok(job)
    }

    fn resolve_videogen_key(&self, adapter_id: &str) -> Result<Option<String>, RouteError> {
        let reference = store::provider_config(&self.app_data, adapter_id)
            .and_then(|c| {
                c.get("credential_ref")
                    .and_then(Json::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| format!("keychain:hutch/videogen/{adapter_id}"));
        if self
            .credentials
            .videogen_key_present(&reference)
            .unwrap_or(false)
        {
            return self
                .credentials
                .videogen_key_resolve(&reference)
                .map(Some)
                .map_err(|err| {
                    (
                        401,
                        "videogen_auth_failed".to_string(),
                        self.scrub_text(&err),
                    )
                });
        }
        if adapter_id == "local" {
            return Ok(None);
        }
        Err((
            401,
            "videogen_key_missing".to_string(),
            format!("configure an API key for videogen adapter '{adapter_id}' first"),
        ))
    }
}

struct RunParams<'a> {
    adapter: &'a dyn VideoGenAdapter,
    req: &'a VideoGenRequest,
    estimate: &'a VideoGenEstimate,
    cache_id: &'a str,
    job_id: &'a str,
    draft_job_id: Option<String>,
    api_key: Option<String>,
    cancel_flag: Arc<AtomicBool>,
    run_id: &'a str,
    now: &'a str,
}

#[allow(clippy::too_many_arguments)]
fn save_progress(
    app_data: &std::path::Path,
    job_id: &str,
    req: &VideoGenRequest,
    estimate: &VideoGenEstimate,
    handle_json: &Json,
    state: &str,
    pct: Option<f64>,
    polls: u64,
    rate_limits: u64,
    now: &str,
) {
    let mut progress = Json::object(vec![
        ("schema_version", Json::string(store::SCHEMA_VERSION)),
        ("job_id", Json::string(job_id)),
        ("state", Json::string(state)),
        ("progress_pct", Json::from(pct)),
        ("polls", Json::from(polls)),
        ("rate_limited_count", Json::from(rate_limits)),
        ("request", req.to_json()),
        ("estimate", estimate.to_json()),
        ("handle", handle_json.clone()),
        ("created_at", Json::string(now)),
    ]);
    set(
        &mut progress,
        "updated_at",
        Json::string(crate::time::now_rfc3339()),
    );
    let _ = store::save_job(app_data, &progress);
}

#[allow(clippy::too_many_arguments)]
fn build_completed_job(
    job_id: &str,
    cache_id: &str,
    cache_hit: bool,
    asset: &GeneratedAsset,
    dims: (u32, u32, f64),
    stats: (u64, u64),
    req: &VideoGenRequest,
    estimate: &VideoGenEstimate,
    provenance: Json,
    created_at: &str,
    updated_at: &str,
) -> Json {
    Json::object(vec![
        ("schema_version", Json::string(store::SCHEMA_VERSION)),
        ("job_id", Json::string(job_id)),
        ("state", Json::string("completed")),
        ("cache_hit", Json::from(cache_hit)),
        ("cache_key", Json::string(cache_id)),
        ("asset_path", Json::string(&asset.path)),
        ("asset_sha256", Json::string(&asset.sha256)),
        ("asset_bytes", Json::from(asset.bytes)),
        ("width", Json::from(dims.0)),
        ("height", Json::from(dims.1)),
        ("duration_s", Json::from(dims.2)),
        ("polls", Json::from(stats.0)),
        ("rate_limited_count", Json::from(stats.1)),
        ("request", req.to_json()),
        ("estimate", estimate.to_json()),
        ("provenance", provenance),
        ("created_at", Json::string(created_at)),
        ("updated_at", Json::string(updated_at)),
    ])
}
