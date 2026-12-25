//! Creator Studio tool catalog definitions (part B).

use crate::json::Json;

use super::{array_prop, bool_prop, item_schema, object_prop, prop, schema, string_prop, tool};

pub(super) fn group_4() -> Vec<Json> {
    vec![
        tool(
            "studio_item_approve",
            "Bind an explicit approval to the scheduled item's content hash (or deny it).",
            "send",
            schema(
                vec![Json::string("plan_id"), Json::string("item_id")],
                vec![
                    prop("plan_id", string_prop("Plan id")),
                    prop("item_id", string_prop("Item id")),
                    prop("approved", bool_prop("true to approve, false to deny")),
                    prop("decided_by", string_prop("Who decided")),
                ],
            ),
        ),
        tool(
            "studio_item_reschedule",
            "Reschedule a missed, failed or scheduled item to a new slot; approval resets.",
            "workspace_write",
            schema(
                vec![
                    Json::string("plan_id"),
                    Json::string("item_id"),
                    Json::string("scheduled_for"),
                ],
                vec![
                    prop("plan_id", string_prop("Plan id")),
                    prop("item_id", string_prop("Item id")),
                    prop("scheduled_for", string_prop("New RFC3339 UTC slot")),
                    prop("timezone", string_prop("IANA timezone label")),
                ],
            ),
        ),
        tool(
            "studio_item_publish",
            "Publish a scheduled item. Refuses unapproved content; idempotent on retry.",
            "send",
            item_schema(),
        ),
    ]
}

pub(super) fn group_5() -> Vec<Json> {
    vec![
        tool(
            "studio_variants_derive",
            "Derive multi-platform variants from one source asset and base copy, validating each.",
            "workspace_write",
            schema(
                vec![Json::string("plan_id"), Json::string("variants")],
                vec![
                    prop("plan_id", string_prop("Plan id")),
                    prop("source_asset_id", string_prop("Source asset id")),
                    prop("base_copy", object_prop("Base copy fitted per platform")),
                    prop("variants", array_prop("Per-platform variant definitions")),
                ],
            ),
        ),
        tool(
            "studio_export_bundle",
            "Write a zero-cloud Export Bundle folder for an item (media, copy, captions, manifest, checklist).",
            "workspace_write",
            item_schema(),
        ),
        tool(
            "studio_workflow_list",
            "List built-in creator/editor workflow templates.",
            "read",
            schema(vec![], vec![]),
        ),
    ]
}

pub(super) fn group_6() -> Vec<Json> {
    vec![
        tool(
            "studio_workflow_run",
            "Run a built-in workflow preset: plan, derived variants, validation and draft schedule.",
            "workspace_write",
            schema(
                vec![Json::string("template")],
                vec![
                    prop(
                        "template",
                        string_prop(
                            "launch_pipeline | shorts_repurpose | weekly_calendar | export_fallback",
                        ),
                    ),
                    prop("campaign", object_prop("Campaign name/brief")),
                    prop("source_asset", object_prop("Source asset metadata")),
                    prop("base_copy", object_prop("Base title/description/hashtags")),
                    prop("variants", array_prop("Per-platform overrides")),
                    prop(
                        "platforms",
                        array_prop("Platforms when variants are omitted"),
                    ),
                    prop("schedule", object_prop("start, interval_seconds, timezone")),
                ],
            ),
        ),
        tool(
            "studio_account_list",
            "List connected accounts with token presence, expiry state and reauth flag (never token values).",
            "read",
            schema(vec![], vec![]),
        ),
    ]
}

pub(super) fn group_7() -> Vec<Json> {
    vec![
        tool(
            "studio_account_connect",
            "Store a platform token bundle in Hutch's secret storage and save an account record.",
            "send",
            schema(
                vec![Json::string("platform"), Json::string("account_id")],
                vec![
                    prop(
                        "platform",
                        string_prop("youtube | instagram | tiktok | x | linkedin | bluesky"),
                    ),
                    prop("account_id", string_prop("Account id")),
                    prop("label", string_prop("Display label")),
                    prop("handle", string_prop("Handle without secrets")),
                    prop(
                        "tokens",
                        object_prop("OAuth token bundle stored only in CredentialStore"),
                    ),
                ],
            ),
        ),
        tool(
            "studio_account_remove",
            "Remove an account record and its stored token slot.",
            "workspace_write",
            schema(
                vec![Json::string("account_id")],
                vec![prop("account_id", string_prop("Account id"))],
            ),
        ),
        tool(
            "studio_account_refresh",
            "Refresh a platform token now and persist rotated tokens atomically.",
            "send",
            schema(
                vec![Json::string("account_id")],
                vec![prop("account_id", string_prop("Account id"))],
            ),
        ),
    ]
}
