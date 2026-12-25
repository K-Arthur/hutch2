//! Creator Studio tool catalog definitions (part A).

use crate::json::Json;

use super::{array_prop, item_schema, object_prop, prop, schema, string_prop, tool};

pub(super) fn group_0() -> Vec<Json> {
    vec![
        tool(
            "studio_status",
            "Read Creator Studio status: plans, accounts, next slot and adapters.",
            "read",
            schema(vec![], vec![]),
        ),
        tool(
            "studio_platforms",
            "List target platforms with character, duration, aspect, size and safe-zone limits.",
            "read",
            schema(vec![], vec![]),
        ),
        tool(
            "studio_plan_create",
            "Create a local-first content plan/campaign (campaign, schedule_policy, optional explicit auto_publish).",
            "workspace_write",
            schema(
                vec![Json::string("campaign")],
                vec![
                    prop(
                        "campaign",
                        object_prop("Campaign name, brand_kit_id and brief"),
                    ),
                    prop(
                        "schedule_policy",
                        object_prop(
                            "missed: prompt|grace_window, grace_seconds, normal_lateness_seconds",
                        ),
                    ),
                    prop(
                        "auto_publish",
                        object_prop(
                            "Explicit auto-publish rule: enabled, platforms, account_ids, max_per_day",
                        ),
                    ),
                    prop(
                        "source_assets",
                        array_prop("Source assets linked to derived variants"),
                    ),
                ],
            ),
        ),
    ]
}

pub(super) fn group_1() -> Vec<Json> {
    vec![
        tool(
            "studio_plan_list",
            "List content plans with item counts by state.",
            "read",
            schema(vec![], vec![]),
        ),
        tool(
            "studio_plan_get",
            "Read a content plan document and its items.",
            "read",
            schema(
                vec![Json::string("plan_id")],
                vec![prop("plan_id", string_prop("Plan id"))],
            ),
        ),
        tool(
            "studio_plan_update",
            "Update campaign metadata, missed-schedule policy or the auto-publish rule.",
            "workspace_write",
            schema(
                vec![Json::string("plan_id")],
                vec![
                    prop("plan_id", string_prop("Plan id")),
                    prop("campaign", object_prop("Campaign fields to update")),
                    prop("schedule_policy", object_prop("Missed schedule policy")),
                    prop("auto_publish", object_prop("Explicit auto-publish rule")),
                ],
            ),
        ),
        tool(
            "studio_plan_delete",
            "Delete a local plan file (items are not published).",
            "workspace_write",
            schema(
                vec![Json::string("plan_id")],
                vec![prop("plan_id", string_prop("Plan id"))],
            ),
        ),
    ]
}

pub(super) fn group_2() -> Vec<Json> {
    vec![
        tool(
            "studio_item_add",
            "Add a post item to a plan (platform, copy, optional media and account).",
            "workspace_write",
            schema(
                vec![Json::string("plan_id"), Json::string("platform")],
                vec![
                    prop("plan_id", string_prop("Plan id")),
                    prop("platform", string_prop("Target platform")),
                    prop(
                        "copy",
                        object_prop("title, description/text, thread, hashtags, chapters, privacy"),
                    ),
                    prop(
                        "media",
                        object_prop("rendered output path/sha256/dimensions/duration/slides"),
                    ),
                    prop("account_id", string_prop("Connected account id")),
                    prop(
                        "publish_mode",
                        string_prop("direct | inbox | export | dry_run"),
                    ),
                    prop("source_asset_id", string_prop("Source asset id")),
                    prop("scheduled_for", string_prop("RFC3339 UTC slot")),
                    prop("timezone", string_prop("IANA timezone label")),
                ],
            ),
        ),
        tool(
            "studio_item_get",
            "Read one plan item.",
            "read",
            item_schema(),
        ),
        tool(
            "studio_item_update",
            "Edit an item; any content edit invalidates approval and reverts to draft.",
            "workspace_write",
            item_schema(),
        ),
    ]
}

pub(super) fn group_3() -> Vec<Json> {
    vec![
        tool(
            "studio_item_validate",
            "Validate platform constraints and rendered media for an item.",
            "read",
            item_schema(),
        ),
        tool(
            "studio_item_draft",
            "Move an idea to draft.",
            "workspace_write",
            item_schema(),
        ),
        tool(
            "studio_item_submit",
            "Validate draft → review (blocks on constraint violations).",
            "workspace_write",
            item_schema(),
        ),
        tool(
            "studio_item_schedule",
            "Schedule a reviewed item (review → scheduled), computing its content hash.",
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
                    prop("scheduled_for", string_prop("RFC3339 UTC slot")),
                    prop("timezone", string_prop("IANA timezone label")),
                ],
            ),
        ),
    ]
}
