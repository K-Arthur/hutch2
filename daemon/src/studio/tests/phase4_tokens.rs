//! Creator Phase 4 token/scheduling hardening: YouTube quota pause without a
//! retry storm and single-flight OAuth refresh under concurrent callers.

use std::sync::{Arc, Barrier};

use crate::json::Json;
use crate::studio::accounts;
use crate::studio::tests::{Reply, context, shared_context};
use crate::studio::util::{format_utc, parse_utc};

use super::phase4_common::{
    connect_account, nested, obj, s, scheduled_vertical, stored_item, text_at,
};

fn assert_quota_failure(item: &Json) -> i64 {
    assert_eq!(text_at(item, &["state"]), "failed");
    assert_eq!(
        text_at(item, &["provider", "last_error", "code"]),
        "youtube_quota_exceeded"
    );
    assert_eq!(
        nested(item, &["provider", "last_error", "retryable"]).and_then(Json::as_bool),
        Some(true)
    );
    let next_attempt = text_at(item, &["provider", "next_attempt_at"]);
    let next_epoch = parse_utc(next_attempt).expect("next attempt utc");
    let first_epoch = parse_utc("2026-12-28T17:00:01Z").expect("first tick utc");
    assert!(
        next_epoch > first_epoch,
        "quota wait must delay retry: {next_attempt}"
    );
    next_epoch
}

#[test]
fn youtube_quota_pauses_until_retry_window_without_retry_storm() {
    let quota =
        r#"{"error":{"code":403,"errors":[{"reason":"quotaExceeded","domain":"youtube.quota"}]}}"#;
    let ctx = context(
        "phase4-yt-quota",
        vec![
            Reply::status(403, quota),
            Reply::ok("{}").with_header("Location", "https://upload.example/session"),
            Reply::status(308, "").with_header("Range", "bytes=0-4"),
            Reply::ok(r#"{"id":"vid-after-quota"}"#),
        ],
    );
    connect_account(&ctx.service, "youtube", "acct_yt_1", None);
    let copy = obj(vec![("title", s("Quota cut")), ("description", s("Quota"))]);
    let (plan_id, item_id) = scheduled_vertical(
        &ctx,
        "youtube_short",
        "acct_yt_1",
        copy,
        b"abcdefgh",
        "2026-12-28T17:00:00Z",
    );
    ctx.service
        .process_due("2026-12-28T17:00:01Z")
        .expect("first tick");
    let next_epoch = assert_quota_failure(&stored_item(&ctx, &plan_id, &item_id));
    assert_eq!(ctx.transport.recorded().len(), 1, "no retry storm");
    ctx.service
        .process_due("2026-12-28T17:00:02Z")
        .expect("early tick");
    assert_eq!(
        ctx.transport.recorded().len(),
        1,
        "no retry before quota window"
    );
    let retry_tick = format_utc(next_epoch + 1);
    ctx.service.process_due(&retry_tick).expect("retry tick");
    let published = stored_item(&ctx, &plan_id, &item_id);
    assert_eq!(text_at(&published, &["state"]), "published");
    assert_eq!(
        nested(&published, &["provider", "attempts"]).and_then(Json::as_u64),
        Some(2)
    );
    assert_eq!(ctx.transport.recorded().len(), 4);
}

#[test]
fn concurrent_expired_refresh_serializes_token_rotation() {
    let replies = vec![
        Reply::ok(
            r#"{"access_token":"access-2","refresh_token":"refresh-2","expires_in":3600,"refresh_expires_in":31536000}"#,
        ),
        Reply::ok(
            r#"{"access_token":"access-3","refresh_token":"refresh-3","expires_in":3600,"refresh_expires_in":31536000}"#,
        ),
    ];
    let ctx = shared_context("phase4-refresh-race", replies);
    connect_account(&ctx.service, "tiktok", "acct_tt_race", None);
    let barrier = Arc::new(Barrier::new(3));
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for _ in 0..2 {
            let service = &ctx.service;
            let barrier = Arc::clone(&barrier);
            handles.push(scope.spawn(move || {
                barrier.wait();
                accounts::refresh_account(service, "acct_tt_race", 1_800_000_000)
            }));
        }
        barrier.wait();
        for handle in handles {
            assert!(handle.join().expect("refresh thread").is_ok());
        }
    });
    let recorded = ctx.transport.recorded();
    assert_eq!(recorded.len(), 2, "{recorded:?}");
    assert!(
        recorded[0].body.contains("refresh_token=refresh-1"),
        "{}",
        recorded[0].body
    );
    assert!(
        recorded[1].body.contains("refresh_token=refresh-2"),
        "second refresh must use the rotated token: {}",
        recorded[1].body
    );
    let stored = ctx
        .credentials
        .stored("keychain:hutch/tiktok/acct_tt_race")
        .expect("stored token");
    assert!(stored.contains("access-3") && stored.contains("refresh-3"));
}
