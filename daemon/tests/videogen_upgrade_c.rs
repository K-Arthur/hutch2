//! Integration tests for Creator Mode Upgrade C: pluggable `VideoGenAdapter`,
//! 480p fast-draft & spend-cap gates, rate-limit backoff and cancel-on-drop.

mod support;
#[path = "videogen_upgrade_c_support/mod.rs"]
mod vg;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use hutch_daemon::json::Json;
use hutch_daemon::sha256::sha256_hex;
use hutch_daemon::store::Store;
use hutch_daemon::studio::StudioService;
use hutch_daemon::studio::videogen::{
    ActiveJobGuard, GenJobStatus, LocalVideoAdapter, MetaMuseAdapter, PollPolicy, VideoGenAdapter,
    VideoGenErrorKind, VideoGenMode, VideoGenRequest, VideoGenResolution, VideoGenStage,
    XaiVideoAdapter, run_poll_loop,
};
use hutch_daemon::supervisor::paths::transcript_path;

use support::TestDir;
use vg::replies::{
    cancelled_ok, meta_completed, xai_completed, xai_req, xai_running, xai_submitted,
};
use vg::{
    FakeCredentials, MockHttp, MockReply, RecordingClock, sample_request, write_capped_policy,
};

const SECRET_XAI: &str = "xai-super-secret-do-not-leak-9988";
const SECRET_META: &str = "meta-muse-secret-do-not-leak-7766";
const FAKE_MP4: &[u8] = b"\x00\x00\x00\x18ftypmp42\xfe\xff\x01\x02BROLL";
const ASSET_URL: &str = "https://assets.x.ai/out/clip.mp4";

fn build_studio(
    dir: &TestDir,
    http: Arc<MockHttp>,
    caps: (Option<f64>, Option<f64>, Option<f64>),
) -> StudioService {
    let app_data = dir.app_data();
    let workspace = dir.path().join("workspace");
    write_capped_policy(&app_data, &workspace, caps.0, caps.1, caps.2);
    let store = Arc::new(Store::open(transcript_path(&app_data)).expect("open store"));
    let creds = FakeCredentials::with_key("keychain:hutch/videogen/xai", SECRET_XAI);
    let mut studio = StudioService::with_transport(app_data, workspace, store, creds, http);
    studio.set_videogen_clock_and_policy(RecordingClock::new(), PollPolicy::default());
    studio
}

#[test]
fn xai_lifecycle_all_modes_cache_hit_and_no_leaked_key() {
    let dir = TestDir::new("vg-xai-life");
    let sha = sha256_hex(FAKE_MP4);
    let http = MockHttp::new(vec![
        xai_submitted("rx_1", Some(101)),
        xai_running(Some(45.0)),
        xai_completed(ASSET_URL, 854, 480, Some(&sha), Some(101)),
        MockReply::bytes(200, FAKE_MP4),
    ]);
    let studio = build_studio(&dir, Arc::clone(&http), (None, None, None));
    let body = xai_req("Warm desk lamp flickering", None, None);
    let job = studio.videogen_submit_draft(&body).expect("submit draft");
    assert_eq!(job.get("state").and_then(Json::as_str), Some("completed"));
    assert_eq!(job.get("cache_hit").and_then(Json::as_bool), Some(false));
    assert_eq!(
        job.get("asset_sha256").and_then(Json::as_str),
        Some(sha.as_str())
    );
    assert!(!job.to_string().contains(SECRET_XAI));
    assert_eq!(http.call_count(), 4);

    let cached = studio.videogen_submit_draft(&body).expect("cache hit");
    assert_eq!(cached.get("cache_hit").and_then(Json::as_bool), Some(true));
    assert_eq!(http.call_count(), 4);
    assert_xai_modes_and_redaction();
}

fn assert_xai_modes_and_redaction() {
    let adapter = XaiVideoAdapter::new();
    assert_eq!(adapter.supported_modes().len(), 6);
    for mode in VideoGenMode::ALL {
        assert!(adapter.supported_modes().contains(&mode));
    }
    let msg = format!("bad key {SECRET_XAI}");
    let bad = MockHttp::new(vec![MockReply::json(
        401,
        Json::object(vec![("error", Json::string(msg))]),
    )]);
    let req = sample_request(
        "xai",
        "grok-imagine-video-1.5-lite",
        VideoGenMode::TextToVideo,
        VideoGenResolution::P480,
        5,
        VideoGenStage::Draft,
    );
    let err = adapter
        .submit(&req, "idem", Some(SECRET_XAI), bad.as_ref())
        .expect_err("401");
    assert_eq!(err.kind, VideoGenErrorKind::AuthRequired);
    assert!(!err.message.contains(SECRET_XAI));
}

#[test]
fn meta_muse_local_adapters_and_loopback_ssrf_guard() {
    let dir = TestDir::new("vg-muse-local");
    let sha = sha256_hex(FAKE_MP4);
    let meta = MetaMuseAdapter::new();
    let http = MockHttp::new(vec![
        MockReply::json(202, Json::object(vec![("id", Json::string("mm_1"))])),
        meta_completed("https://video.xx.fbcdn.net/mm_1.mp4", &sha),
        MockReply::bytes(200, FAKE_MP4),
    ]);
    let req = sample_request(
        "meta_muse",
        "muse-video-2-fast",
        VideoGenMode::ReferenceToVideo,
        VideoGenResolution::P480,
        5,
        VideoGenStage::Draft,
    );
    let handle = meta
        .submit(&req, "k1", Some(SECRET_META), http.as_ref())
        .expect("submit");
    let GenJobStatus::Succeeded { download_url, .. } = meta
        .poll(&handle, Some(SECRET_META), http.as_ref())
        .expect("poll")
    else {
        panic!("expected succeeded status");
    };
    let dest = dir.path().join("meta.mp4");
    let asset = meta
        .download(
            &download_url,
            &dest,
            Some(&sha),
            1024 * 1024,
            Some(SECRET_META),
            http.as_ref(),
        )
        .expect("dl");
    assert_eq!(asset.sha256, sha);
    assert_eq!(std::fs::read(&dest).expect("read"), FAKE_MP4);
    assert_local_and_ssrf();
}

fn assert_local_and_ssrf() {
    let ssrf = LocalVideoAdapter::with_base_url("http://evil.example.com:8188");
    assert!(matches!(ssrf, Err(e) if e.kind == VideoGenErrorKind::SsrfBlocked));
    let req = sample_request(
        "local",
        "ltx-video-local",
        VideoGenMode::ExtendClip,
        VideoGenResolution::P480,
        5,
        VideoGenStage::Draft,
    );
    let est = LocalVideoAdapter::new().estimate_cost(&req).expect("est");
    assert_eq!(est.usd, 0.0);
    assert_eq!(est.basis, "local_zero_cost");
}

#[test]
fn rate_limit_429_staggering_timeout_and_cancel_on_drop() {
    let adapter = XaiVideoAdapter::new();
    let req = sample_request(
        "xai",
        "grok-imagine-video-1.5-lite",
        VideoGenMode::TextToVideo,
        VideoGenResolution::P480,
        5,
        VideoGenStage::Draft,
    );
    let http = MockHttp::new(vec![
        xai_submitted("rx_rl", None),
        MockReply::json_headers(
            429,
            vec![("Retry-After", "12")],
            Json::object(vec![("error", Json::string("slow down"))]),
        ),
        xai_completed(ASSET_URL, 854, 480, None, None),
    ]);
    let handle = adapter
        .submit(&req, "idem_rl", Some(SECRET_XAI), http.as_ref())
        .expect("sub");
    let clock = RecordingClock::new();
    let cancel = Arc::new(AtomicBool::new(false));
    let mut guard = ActiveJobGuard::new(&adapter, handle, Some(SECRET_XAI.into()), http, cancel);
    let policy = PollPolicy {
        min_interval_s: 1,
        max_backoff_s: 60,
        timeout_s: 600,
        max_download_bytes: 1024,
    };
    let done = run_poll_loop(&mut guard, &policy, clock.as_ref(), |_, _, _, _| {}).expect("done");
    assert_eq!(done.rate_limited_count, 1);
    assert!(clock.sleeps()[0] >= Duration::from_secs(5));
    assert!(clock.sleeps()[1] >= Duration::from_secs(12));
    assert_drop_and_timeout_cancel(&adapter, &req);
}

fn assert_drop_and_timeout_cancel(adapter: &XaiVideoAdapter, req: &VideoGenRequest) {
    let drop_http = MockHttp::new(vec![xai_submitted("rx_drop", None), cancelled_ok()]);
    let handle = adapter
        .submit(req, "idem_drop", Some(SECRET_XAI), drop_http.as_ref())
        .expect("sub");
    let key = Some(SECRET_XAI.into());
    {
        let _guard = ActiveJobGuard::new(
            adapter,
            handle,
            key.clone(),
            Arc::clone(&drop_http) as _,
            Arc::new(AtomicBool::new(false)),
        );
    }
    assert_eq!(drop_http.calls().last().expect("cancel").method, "DELETE");

    let to_http = MockHttp::new(vec![
        xai_submitted("rx_to", None),
        xai_running(None),
        xai_running(None),
        cancelled_ok(),
    ]);
    let to_handle = adapter
        .submit(req, "idem_to", Some(SECRET_XAI), to_http.as_ref())
        .expect("sub");
    let policy = PollPolicy {
        min_interval_s: 5,
        max_backoff_s: 10,
        timeout_s: 10,
        max_download_bytes: 1024,
    };
    let err = {
        let mut g = ActiveJobGuard::new(
            adapter,
            to_handle,
            key,
            Arc::clone(&to_http) as _,
            Arc::new(AtomicBool::new(false)),
        );
        run_poll_loop(
            &mut g,
            &policy,
            RecordingClock::new().as_ref(),
            |_, _, _, _| {},
        )
    };
    assert_eq!(err.expect_err("timeout").kind, VideoGenErrorKind::Timeout);
    assert_eq!(to_http.calls().last().expect("cancel").method, "DELETE");
}

#[test]
fn spend_cap_refuses_pre_network_and_accumulates_budget_ticks() {
    let dir = TestDir::new("vg-spend-cap");
    let http = MockHttp::new(vec![
        xai_submitted("rx_c1", None),
        xai_completed(ASSET_URL, 854, 480, None, None),
        MockReply::bytes(200, FAKE_MP4),
    ]);
    let studio = build_studio(
        &dir,
        Arc::clone(&http),
        (Some(0.15), Some(0.15), Some(0.15)),
    );
    let first = xai_req("First 480p draft", None, Some("run_vg_cap"));
    assert!(studio.videogen_submit_draft(&first).is_ok());
    let calls_before = http.call_count();
    let second = xai_req("Second draft hits cap", None, Some("run_vg_cap"));
    let est = studio.videogen_estimate(&second).expect("estimate");
    assert_eq!(
        est.get("spend_allowed").and_then(Json::as_bool),
        Some(false)
    );
    let (status, code, _) = studio
        .videogen_submit_draft(&second)
        .expect_err("cap block");
    assert_eq!((status, code.as_str()), (402, "spend_cap_exceeded"));
    assert_eq!(http.call_count(), calls_before);
}

#[test]
fn draft_480p_and_1080p_promotion_gate() {
    let dir = TestDir::new("vg-promo");
    let http = MockHttp::new(vec![
        xai_submitted("rx_d", Some(778899)),
        xai_completed(ASSET_URL, 854, 480, None, Some(778899)),
        MockReply::bytes(200, FAKE_MP4),
        xai_submitted("rx_f", Some(778899)),
        xai_completed(ASSET_URL, 1920, 1080, None, Some(778899)),
        MockReply::bytes(200, FAKE_MP4),
    ]);
    let studio = build_studio(&dir, Arc::clone(&http), (None, None, None));
    let hd = xai_req("HD without confirm", Some("1080p"), None);
    let (status, code, _) = studio.videogen_submit_draft(&hd).expect_err("gate");
    assert_eq!((status, code.as_str()), (409, "confirmation_required"));
    assert_eq!(http.call_count(), 0);

    let draft = studio
        .videogen_submit_draft(&xai_req("City timelapse", None, None))
        .expect("draft");
    let draft_id = draft.get("job_id").and_then(Json::as_str).expect("id");
    let calls_before = http.call_count();
    let deny = Json::object(vec![("confirmed", Json::from(false))]);
    let (status, code, _) = studio
        .videogen_promote_job(draft_id, &deny)
        .expect_err("promo gate");
    assert_eq!((status, code.as_str()), (409, "confirmation_required"));
    assert_eq!(http.call_count(), calls_before);

    let ok = Json::object(vec![
        ("confirmed", Json::from(true)),
        ("resolution", Json::string("1080p")),
    ]);
    let promoted = studio
        .videogen_promote_job(draft_id, &ok)
        .expect("promoted");
    let model = promoted
        .get("request")
        .and_then(|r| r.get("model"))
        .and_then(Json::as_str);
    let parent = promoted
        .get("provenance")
        .and_then(|p| p.get("draft_job_id"))
        .and_then(Json::as_str);
    let seed = promoted
        .get("provenance")
        .and_then(|p| p.get("seed"))
        .and_then(Json::as_u64);
    assert_eq!(model, Some("grok-imagine-video-1.5"));
    assert_eq!(parent, Some(draft_id));
    assert_eq!(seed, Some(778899));
}
