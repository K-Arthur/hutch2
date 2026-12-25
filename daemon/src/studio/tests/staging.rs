//! BYO media staging: settings validation, key custody, the connection test
//! and the stage → publish → delete cycle against a recording transport.

use crate::json::{self, Json};
use crate::studio::platform::Platform;
use crate::studio::staging::{self, SECRET_REF};
use crate::studio::tests::{Reply, TestContext, context, media_file};
use crate::studio::util::set;

const ACCESS_KEY: &str = "AKIAIOSFODNN7EXAMPLE";
const SECRET_KEY: &str = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";

fn body(extra: Vec<(&str, Json)>) -> Json {
    let mut fields = vec![
        ("tier", Json::string("s3")),
        (
            "endpoint",
            Json::string("https://acct.r2.cloudflarestorage.com/"),
        ),
        ("bucket", Json::string("hutch-staging")),
        ("region", Json::string("auto")),
        ("key_prefix", Json::string("hutch/out")),
        ("access_key_id", Json::string(ACCESS_KEY)),
        ("secret_access_key", Json::string(SECRET_KEY)),
    ];
    fields.retain(|(name, _)| !extra.iter().any(|(key, _)| key == name));
    fields.extend(extra);
    Json::object(fields)
}

fn configured(name: &str, replies: Vec<Reply>) -> TestContext {
    let ctx = context(name, replies);
    staging::put(&ctx.service, &body(vec![])).expect("put staging");
    ctx
}

fn field<'a>(value: &'a Json, key: &str) -> &'a str {
    value.get(key).and_then(Json::as_str).unwrap_or("")
}

fn code_of(result: Result<Json, crate::studio::RouteError>) -> String {
    result.expect_err("expected an error").1
}

#[test]
fn unconfigured_staging_reports_the_export_bundle_tier() {
    let ctx = context("stg-empty", vec![]);
    let view = staging::view(&ctx.service).expect("view");
    assert_eq!(field(&view, "tier"), "export");
    assert_eq!(view.get("configured").and_then(Json::as_bool), Some(false));
    assert!(!staging::is_ready(&ctx.service));
}

#[test]
fn saving_normalises_settings_and_keeps_the_key_pair_in_the_keychain_only() {
    let ctx = configured("stg-save", vec![]);
    let view = staging::view(&ctx.service).expect("view");
    assert_eq!(
        field(&view, "endpoint"),
        "https://acct.r2.cloudflarestorage.com"
    );
    assert_eq!(field(&view, "key_prefix"), "hutch/out/");
    assert_eq!(field(&view, "access_key_id_masked"), "AKIA…MPLE");
    assert!(staging::is_ready(&ctx.service));
    let stored = ctx.credentials.stored(SECRET_REF).expect("keychain entry");
    assert!(stored.contains(SECRET_KEY));
    let file = std::fs::read_to_string(ctx.app_data.join("studio/staging.json")).expect("file");
    assert!(
        !file.contains(SECRET_KEY) && !file.contains(ACCESS_KEY),
        "{file}"
    );
    assert!(!view.to_string().contains(SECRET_KEY));
}

#[test]
fn updating_without_new_keys_keeps_the_stored_pair() {
    let ctx = configured("stg-update", vec![]);
    let update = body(vec![("bucket", Json::string("other-bucket"))]);
    let Json::Object(mut fields) = update else {
        panic!("object");
    };
    fields.retain(|(name, _)| !name.starts_with("access") && !name.starts_with("secret"));
    staging::put(&ctx.service, &Json::Object(fields)).expect("update");
    assert_eq!(
        field(&staging::view(&ctx.service).expect("view"), "bucket"),
        "other-bucket"
    );
    assert!(
        ctx.credentials
            .stored(SECRET_REF)
            .expect("kept")
            .contains(SECRET_KEY)
    );
}

#[test]
fn invalid_settings_are_refused_with_specific_codes() {
    let ctx = context("stg-invalid", vec![]);
    let put = |extra| staging::put(&ctx.service, &body(extra));
    let endpoint = |value: &str| vec![("endpoint", Json::string(value))];
    assert_eq!(
        code_of(put(endpoint("http://plain.example.com"))),
        "invalid_endpoint"
    );
    assert_eq!(
        code_of(put(endpoint("https://host.example.com/path"))),
        "invalid_endpoint"
    );
    assert_eq!(
        code_of(put(vec![("bucket", Json::string("A_B"))])),
        "invalid_bucket"
    );
    assert_eq!(
        code_of(put(vec![("region", Json::string(""))])),
        "invalid_region"
    );
    assert_eq!(
        code_of(put(vec![("key_prefix", Json::string("../x"))])),
        "invalid_key_prefix"
    );
    assert_eq!(
        code_of(put(vec![("access_key_id", Json::string("short"))])),
        "invalid_staging_keys"
    );
    assert_eq!(
        code_of(put(vec![("tier", Json::string("export"))])),
        "invalid_tier"
    );
    assert_eq!(
        code_of(put(vec![("surprise", Json::from(true))])),
        "invalid_request"
    );
    assert!(!staging::is_ready(&ctx.service));
}

#[test]
fn connection_test_uploads_reads_back_and_deletes_with_signed_urls() {
    let replies = vec![
        Reply::ok(""),
        Reply::ok("hutch staging test"),
        Reply::status(204, ""),
    ];
    let ctx = configured("stg-test", replies);
    let result = staging::test(&ctx.service).expect("test");
    assert_eq!(result.get("ok").and_then(Json::as_bool), Some(true));
    let sent = ctx.transport.recorded();
    let methods: Vec<&str> = sent.iter().map(|item| item.method.as_str()).collect();
    assert_eq!(methods, ["PUT", "GET", "DELETE"]);
    for request in &sent {
        assert!(
            request
                .url
                .starts_with("https://acct.r2.cloudflarestorage.com/hutch-staging/hutch/out/"),
            "{}",
            request.url
        );
        assert!(request.url.contains("X-Amz-Expires=900"), "{}", request.url);
        assert!(request.url.contains("X-Amz-Signature="), "{}", request.url);
        assert!(!request.url.contains(SECRET_KEY));
    }
    let saved = staging::view(&ctx.service).expect("view");
    assert_eq!(
        saved
            .get("last_test")
            .and_then(|t| t.get("ok"))
            .and_then(Json::as_bool),
        Some(true)
    );
}

#[test]
fn a_refused_upload_is_recorded_as_a_failed_test_not_an_error() {
    let ctx = configured("stg-test-fail", vec![Reply::status(403, "denied")]);
    let result = staging::test(&ctx.service).expect("test result");
    assert_eq!(result.get("ok").and_then(Json::as_bool), Some(false));
    assert!(field(&result, "message").contains("HTTP 403"), "{result}");
    let saved = staging::view(&ctx.service).expect("view");
    let last = saved.get("last_test").expect("last test");
    assert_eq!(last.get("ok").and_then(Json::as_bool), Some(false));
}

fn reel_media(ctx: &TestContext) -> Json {
    let mut media = media_file(ctx, "renders/reel.mp4", b"reel-bytes");
    std::fs::write(ctx.workspace.join("renders/cover.jpg"), b"cover-bytes").expect("cover");
    set(&mut media, "cover_path", Json::string("renders/cover.jpg"));
    media
}

#[test]
fn local_reel_media_is_staged_published_and_deleted() {
    let replies = vec![
        Reply::ok(""),
        Reply::ok(""),
        Reply::status(204, ""),
        Reply::status(204, ""),
    ];
    let ctx = configured("stg-reel", replies);
    let media = reel_media(&ctx);
    let staged = staging::stage_for_publish(&ctx.service, Platform::InstagramReel, Some(&media))
        .expect("stage")
        .expect("staged");
    let video = field(&staged.media, "public_url");
    let cover = field(&staged.media, "cover_public_url");
    assert!(video.starts_with("https://acct.r2.cloudflarestorage.com/hutch-staging/hutch/out/"));
    assert!(
        video.contains("X-Amz-Expires=900") && cover.contains(".jpg?"),
        "{video} {cover}"
    );
    let summary = staging::release(&ctx.service, &staged);
    assert_eq!(summary.get("deleted").and_then(Json::as_u64), Some(2));
    assert_eq!(summary.get("delete_failed").and_then(Json::as_u64), Some(0));
    let methods: Vec<String> = ctx
        .transport
        .recorded()
        .into_iter()
        .map(|r| r.method)
        .collect();
    assert_eq!(methods, ["PUT", "PUT", "DELETE", "DELETE"]);
}

#[test]
fn media_that_already_has_a_public_url_is_not_staged() {
    let ctx = configured("stg-public", vec![]);
    let mut media = media_file(&ctx, "renders/reel.mp4", b"reel-bytes");
    set(
        &mut media,
        "public_url",
        Json::string("https://cdn.example.com/a.mp4"),
    );
    let staged = staging::stage_for_publish(&ctx.service, Platform::InstagramReel, Some(&media));
    assert!(staged.expect("ok").is_none());
    assert!(ctx.transport.recorded().is_empty());
}

#[test]
fn only_instagram_adapters_stage_and_only_when_configured() {
    let replies = vec![];
    let ctx = configured("stg-scope", replies);
    let media = reel_media(&ctx);
    let youtube = staging::stage_for_publish(&ctx.service, Platform::YouTubeShort, Some(&media));
    assert!(youtube.expect("ok").is_none());
    let bare = context("stg-bare", vec![]);
    let bare_media = reel_media(&bare);
    let none =
        staging::stage_for_publish(&bare.service, Platform::InstagramReel, Some(&bare_media));
    assert!(none.expect("ok").is_none());
}

#[test]
fn a_failed_upload_aborts_staging_and_cleans_up_what_was_uploaded() {
    let replies = vec![
        Reply::ok(""),
        Reply::status(500, "boom"),
        Reply::status(204, ""),
    ];
    let ctx = configured("stg-partial", replies);
    let media = reel_media(&ctx);
    let failure = staging::stage_for_publish(&ctx.service, Platform::InstagramReel, Some(&media))
        .err()
        .expect("failure");
    assert_eq!(failure.code, "staging_upload_failed");
    assert!(!failure.message.contains(SECRET_KEY));
    let methods: Vec<String> = ctx
        .transport
        .recorded()
        .into_iter()
        .map(|r| r.method)
        .collect();
    assert_eq!(methods, ["PUT", "PUT", "DELETE"]);
}

#[test]
fn removing_staging_clears_the_keychain_entry_and_the_config() {
    let ctx = configured("stg-remove", vec![]);
    let result = staging::remove(&ctx.service).expect("remove");
    assert_eq!(
        result.get("key_removed").and_then(Json::as_bool),
        Some(true)
    );
    assert!(ctx.credentials.stored(SECRET_REF).is_none());
    assert!(!staging::is_ready(&ctx.service));
    let parsed =
        json::parse(&staging::view(&ctx.service).expect("view").to_string()).expect("json");
    assert_eq!(field(&parsed, "tier"), "export");
}
