//! Extended Upgrade B agent tool catalog: style memory, tool preflight, VFR
//! ingest/sync/script match, EditPlan gate, NLE export, and delivery-check QC.

use crate::json::Json;

pub(super) fn list_assistant_tools() -> Vec<Json> {
    let mut out = Vec::new();
    out.extend(style_and_preflight_tools());
    out.extend(ingest_tools());
    out.extend(edit_plan_tools());
    out.extend(export_and_qc_tools());
    out
}

fn style_and_preflight_tools() -> Vec<Json> {
    vec![
        tool(
            "video_tool_preflight",
            "Cached preflight check for FFmpeg, HW encoder, Whisper/STT, and optional tools with fallbacks.",
            "read",
            false,
            schema(vec![], vec![prop("refresh", bool_prop("Bypass cache"))]),
        ),
        tool(
            "style_profile_get",
            "Read a CreatorStyleProfile merged with workspace overrides (preserving user hard_no blocks).",
            "read",
            false,
            schema(
                vec![Json::string("profile_id")],
                vec![prop("profile_id", str_prop("Profile id"))],
            ),
        ),
        tool(
            "style_profile_save",
            "Create or update a versioned CreatorStyleProfile.",
            "workspace_write",
            true,
            open_schema(),
        ),
        tool(
            "style_profile_confirm",
            "Confirm a proposed CreatorStyleProfile and record its confirmation hash in C3.",
            "workspace_write",
            true,
            schema(
                vec![Json::string("profile_id")],
                vec![prop("profile_id", str_prop("Profile id"))],
            ),
        ),
        tool(
            "style_analyze",
            "Inspect sample edited videos and propose a CreatorStyleProfile.",
            "read",
            false,
            schema(
                vec![Json::string("paths")],
                vec![
                    prop("paths", Json::object(vec![("type", Json::string("array"))])),
                    prop("profile_id", str_prop("Optional id")),
                    prop("save", bool_prop("Persist draft proposal")),
                ],
            ),
        ),
    ]
}

fn ingest_tools() -> Vec<Json> {
    vec![
        tool(
            "media_normalize_vfr",
            "Non-destructively normalize VFR footage to CFR.",
            "render",
            true,
            schema(
                vec![Json::string("path")],
                vec![
                    prop("path", str_prop("Workspace source path")),
                    prop("output", str_prop("Optional workspace output path")),
                    prop("target_fps", str_prop("Optional CFR target (e.g. 30/1)")),
                ],
            ),
        ),
        tool(
            "media_sync_multicam",
            "Align multi-camera or screen sources by audio waveform cross-correlation.",
            "read",
            false,
            schema(
                vec![Json::string("reference_path"), Json::string("targets")],
                vec![
                    prop("reference_path", str_prop("Primary reference video path")),
                    prop(
                        "targets",
                        Json::object(vec![("type", Json::string("array"))]),
                    ),
                    prop(
                        "auto_normalize_vfr",
                        bool_prop("Normalize VFR sources first"),
                    ),
                ],
            ),
        ),
        tool(
            "media_match_script",
            "Align word-level transcripts to script lines and rank the cleanest takes.",
            "read",
            false,
            open_schema(),
        ),
    ]
}

fn edit_plan_tools() -> Vec<Json> {
    vec![
        tool(
            "edit_plan_create",
            "Generate a typed EditPlan artifact without cutting or rendering.",
            "workspace_write",
            true,
            open_schema(),
        ),
        tool(
            "edit_plan_get",
            "Read an EditPlan artifact and its approval/hash status.",
            "read",
            false,
            schema(
                vec![Json::string("edit_plan_id")],
                vec![prop("edit_plan_id", str_prop("EditPlan id"))],
            ),
        ),
        tool(
            "edit_plan_approve",
            "Approve or deny an EditPlan, binding its SHA-256 hash and enforcing hard_no rules.",
            "workspace_write",
            true,
            schema(
                vec![Json::string("edit_plan_id")],
                vec![
                    prop("edit_plan_id", str_prop("EditPlan id")),
                    prop("approved", bool_prop("true to approve, false to deny")),
                    prop("decided_by", str_prop("Approver identifier")),
                ],
            ),
        ),
        tool(
            "edit_plan_revise",
            "Apply targeted revision diffs and report affected segments.",
            "workspace_write",
            true,
            open_schema(),
        ),
        tool(
            "cut_and_render",
            "Execute cut-and-render; gated on an approved EditPlan id or revision diff.",
            "render",
            true,
            open_schema(),
        ),
    ]
}

fn export_and_qc_tools() -> Vec<Json> {
    vec![
        tool(
            "media_nle_export",
            "Export project timeline to FCPXML, Premiere XML (xmeml), OTIO, and cut_report.md.",
            "workspace_write",
            true,
            schema(
                vec![Json::string("project_id")],
                vec![
                    prop("project_id", str_prop("Project id")),
                    prop(
                        "formats",
                        Json::object(vec![("type", Json::string("array"))]),
                    ),
                    prop("output_dir", str_prop("Workspace output directory")),
                ],
            ),
        ),
        tool(
            "delivery_check",
            "Run verified Self-QC with contact sheets and audio peak stats.",
            "read",
            false,
            open_schema(),
        ),
        tool(
            "delivery_check_resolve",
            "Confirm or dismiss a flagged QC finding and recompute ready_for_delivery.",
            "workspace_write",
            true,
            schema(
                vec![
                    Json::string("qc_id"),
                    Json::string("finding_id"),
                    Json::string("resolution"),
                ],
                vec![
                    prop("qc_id", str_prop("QC report id")),
                    prop("finding_id", str_prop("Finding id")),
                    prop(
                        "resolution",
                        str_prop("confirmed_defect or dismissed_intentional"),
                    ),
                    prop("note", str_prop("Optional note")),
                ],
            ),
        ),
    ]
}

fn tool(
    name: &str,
    description: &str,
    action_class: &str,
    mutates: bool,
    input_schema: Json,
) -> Json {
    Json::object(vec![
        ("name", Json::string(name)),
        ("description", Json::string(description)),
        ("action_class", Json::string(action_class)),
        ("mutates", Json::from(mutates)),
        ("input_schema", input_schema),
    ])
}

fn schema(required: Vec<Json>, properties: Vec<(String, Json)>) -> Json {
    Json::object(vec![
        ("type", Json::string("object")),
        ("required", Json::Array(required)),
        ("properties", Json::Object(properties)),
    ])
}

fn open_schema() -> Json {
    Json::object(vec![
        ("type", Json::string("object")),
        ("additionalProperties", Json::from(true)),
    ])
}

fn prop(name: &str, value: Json) -> (String, Json) {
    (name.to_string(), value)
}

fn str_prop(description: &str) -> Json {
    Json::object(vec![
        ("type", Json::string("string")),
        ("description", Json::string(description)),
    ])
}

fn bool_prop(description: &str) -> Json {
    Json::object(vec![
        ("type", Json::string("boolean")),
        ("description", Json::string(description)),
    ])
}
