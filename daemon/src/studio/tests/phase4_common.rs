//! Shared fixtures for the Creator Phase 4 platform hardening tests.

use crate::json::Json;
use crate::studio::StudioService;
use crate::studio::accounts;
use crate::studio::tests::{TestContext, media_file, plan_json};

pub(super) fn s(value: &str) -> Json {
    Json::string(value)
}

pub(super) fn obj(fields: Vec<(&str, Json)>) -> Json {
    Json::object(fields)
}

pub(super) fn nested<'a>(value: &'a Json, path: &[&str]) -> Option<&'a Json> {
    let mut current = value;
    for key in path {
        current = current.get(key)?;
    }
    Some(current)
}

pub(super) fn text_at<'a>(value: &'a Json, path: &[&str]) -> &'a str {
    nested(value, path).and_then(Json::as_str).unwrap_or("")
}

pub(super) fn connect_account(
    service: &StudioService,
    platform: &str,
    account_id: &str,
    external: Option<&str>,
) {
    let tokens = obj(vec![
        ("access_token", s("access-1")),
        ("refresh_token", s("refresh-1")),
        ("client_id", s("client-id")),
        ("client_secret", s("client-secret")),
        ("expires_in", Json::from(31_536_000u64)),
    ]);
    let mut fields = vec![
        ("platform", s(platform)),
        ("account_id", s(account_id)),
        ("label", s("Phase 4")),
        ("tokens", tokens),
    ];
    if let Some(external) = external {
        fields.push(("external_account_id", s(external)));
    }
    accounts::upsert_account(service, &obj(fields)).expect("connect account");
}

fn create_plan(ctx: &TestContext) -> String {
    let plan = ctx
        .service
        .create_plan(&obj(vec![("campaign", obj(vec![("name", s("Phase 4"))]))]))
        .expect("plan");
    plan.get("plan_id")
        .and_then(Json::as_str)
        .expect("plan id")
        .to_string()
}

fn draft_item(
    ctx: &TestContext,
    plan_id: &str,
    platform: &str,
    mode: &str,
    account_id: &str,
    copy: Json,
    media: Json,
) -> String {
    let item = ctx
        .service
        .add_item(
            plan_id,
            &obj(vec![
                ("platform", s(platform)),
                ("publish_mode", s(mode)),
                ("account_id", s(account_id)),
                ("copy", copy),
                ("media", media),
            ]),
        )
        .expect("item");
    item.get("item_id")
        .and_then(Json::as_str)
        .expect("item id")
        .to_string()
}

pub(super) struct Scheduled<'a> {
    pub(super) ctx: &'a TestContext,
    pub(super) platform: &'a str,
    pub(super) mode: &'a str,
    pub(super) account_id: &'a str,
    pub(super) copy: Json,
    pub(super) media: Json,
    pub(super) slot: &'a str,
}

pub(super) fn schedule(input: Scheduled<'_>) -> (String, String) {
    let plan_id = create_plan(input.ctx);
    let item_id = draft_item(
        input.ctx,
        &plan_id,
        input.platform,
        input.mode,
        input.account_id,
        input.copy,
        input.media,
    );
    let ctx = input.ctx;
    ctx.service.submit_item(&plan_id, &item_id).expect("submit");
    ctx.service
        .schedule_item(
            &plan_id,
            &item_id,
            &obj(vec![
                ("scheduled_for", s(input.slot)),
                ("timezone", s("UTC")),
            ]),
        )
        .expect("schedule");
    ctx.service
        .approve_item(
            &plan_id,
            &item_id,
            &obj(vec![
                ("approved", Json::from(true)),
                ("decided_by", s("phase4")),
            ]),
        )
        .expect("approve");
    (plan_id, item_id)
}

pub(super) fn scheduled_vertical(
    ctx: &TestContext,
    platform: &str,
    account_id: &str,
    copy: Json,
    bytes: &[u8],
    slot: &str,
) -> (String, String) {
    let media = media_file(ctx, "renders/short.mp4", bytes);
    schedule(Scheduled {
        ctx,
        platform,
        mode: "direct",
        account_id,
        copy,
        media,
        slot,
    })
}

pub(super) fn stored_item(ctx: &TestContext, plan_id: &str, item_id: &str) -> Json {
    plan_json(ctx, plan_id)
        .get("items")
        .and_then(Json::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("item_id").and_then(Json::as_str) == Some(item_id))
                .cloned()
        })
        .expect("stored item")
}
