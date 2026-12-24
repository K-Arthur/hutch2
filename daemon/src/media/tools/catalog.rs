//! Agent tool catalog and JSON input schemas.

use crate::json::Json;

pub(super) fn list() -> Json {
    let mut tools = Vec::new();
    tools.extend(catalog_inspect());
    tools.extend(catalog_project());
    tools.extend(catalog_render());
    tools.extend(catalog_jobs());
    Json::Array(tools)
}

fn catalog_inspect() -> Vec<Json> {
    vec![
        tool(
            "media_probe",
            "Inspect a workspace media source: streams, codecs, duration, aspect ratio.",
            "read",
            false,
            schema(
                vec![Json::string("path")],
                vec![prop(
                    "path",
                    string_prop("Workspace-relative or in-workspace media path"),
                )],
            ),
        ),
        tool(
            "media_analyze",
            "Analyze silence intervals, scene cuts and word-level transcript cues (local whisper when configured).",
            "read",
            false,
            analyze_schema(),
        ),
        tool(
            "media_verify",
            "Verify a rendered or source file: streams, dimensions, duration, audio presence, loudness and keyframe grabs.",
            "read",
            false,
            verify_schema(),
        ),
        tool(
            "media_thumbnail",
            "Extract a single frame as PNG/JPEG into the workspace for visual inspection.",
            "workspace_write",
            true,
            thumbnail_schema(),
        ),
    ]
}

fn catalog_project() -> Vec<Json> {
    vec![
        tool(
            "media_project_create",
            "Create a non-destructive edit project from workspace assets (probes and hashes sources).",
            "workspace_write",
            true,
            create_schema(),
        ),
        tool(
            "media_project_get",
            "Read the current edit project document and revision.",
            "read",
            false,
            schema(
                vec![Json::string("project_id")],
                vec![prop(
                    "project_id",
                    string_prop("Project id from media_project_create"),
                )],
            ),
        ),
        tool(
            "media_timeline_apply",
            "Apply a non-destructive timeline op (trim_clip, split_clip, delete_clip/ripple, insert_clip, reorder_clips, remove_silence, set_reframe, set_audio, set_captions, set_canvas).",
            "workspace_write",
            true,
            apply_schema(),
        ),
        tool(
            "media_timeline_undo",
            "Restore the previous project revision as a new revision.",
            "workspace_write",
            true,
            undo_schema(),
        ),
    ]
}

fn catalog_render() -> Vec<Json> {
    vec![
        tool(
            "media_render_preview",
            "Queue a fast low-resolution preview render with verification hooks; returns a job snapshot.",
            "render",
            true,
            render_schema("preview"),
        ),
        tool(
            "media_render_final",
            "Queue a full-quality verified render (stream-copy when possible, hardware encode with CPU fallback); returns a job snapshot.",
            "render",
            true,
            render_schema("final"),
        ),
    ]
}

fn catalog_jobs() -> Vec<Json> {
    vec![
        tool(
            "media_job_status",
            "Read a render job snapshot (state, progress, percent, fps, eta_seconds, encoder, verification, output).",
            "read",
            false,
            schema(
                vec![Json::string("job_id")],
                vec![prop("job_id", string_prop("Render job id"))],
            ),
        ),
        tool(
            "media_job_cancel",
            "Cancel a queued or running render; cancels the subprocess and removes temp files.",
            "render",
            true,
            schema(
                vec![Json::string("job_id")],
                vec![prop("job_id", string_prop("Render job id"))],
            ),
        ),
    ]
}

fn analyze_schema() -> Json {
    schema(
        vec![Json::string("path")],
        vec![
            prop(
                "path",
                string_prop("Workspace-relative or in-workspace media path"),
            ),
            prop(
                "silence_db",
                Json::object(vec![("type", Json::string("number"))]),
            ),
            prop(
                "min_silence_ms",
                Json::object(vec![("type", Json::string("integer"))]),
            ),
            prop(
                "scene_threshold",
                Json::object(vec![("type", Json::string("number"))]),
            ),
        ],
    )
}

fn create_schema() -> Json {
    let asset_item = Json::object(vec![
        ("type", Json::string("object")),
        ("required", Json::Array(vec![Json::string("path")])),
        (
            "properties",
            Json::Object(vec![
                prop("path", string_prop("Asset path inside the workspace")),
                prop("id", string_prop("Optional asset id")),
                prop(
                    "kind",
                    Json::object(vec![
                        ("type", Json::string("string")),
                        (
                            "enum",
                            Json::Array(vec![Json::string("video"), Json::string("audio")]),
                        ),
                    ]),
                ),
            ]),
        ),
    ]);
    schema(
        vec![Json::string("assets")],
        vec![
            prop(
                "assets",
                Json::object(vec![
                    ("type", Json::string("array")),
                    ("minItems", Json::from(1)),
                    ("items", asset_item),
                ]),
            ),
            prop("name", string_prop("Optional project name")),
            prop(
                "canvas",
                Json::object(vec![
                    ("type", Json::string("object")),
                    (
                        "properties",
                        Json::Object(vec![
                            prop(
                                "width",
                                Json::object(vec![("type", Json::string("integer"))]),
                            ),
                            prop(
                                "height",
                                Json::object(vec![("type", Json::string("integer"))]),
                            ),
                            prop("fps", Json::object(vec![("type", Json::string("string"))])),
                        ]),
                    ),
                ]),
            ),
        ],
    )
}

fn apply_schema() -> Json {
    schema(
        vec![Json::string("project_id"), Json::string("op")],
        vec![
            prop("project_id", string_prop("Project id")),
            prop(
                "expected_revision",
                Json::object(vec![("type", Json::string("integer"))]),
            ),
            prop(
                "op",
                Json::object(vec![
                    ("type", Json::string("object")),
                    (
                        "description",
                        Json::string("Operation object with a type field"),
                    ),
                ]),
            ),
        ],
    )
}

fn undo_schema() -> Json {
    schema(
        vec![Json::string("project_id")],
        vec![
            prop("project_id", string_prop("Project id")),
            prop(
                "expected_revision",
                Json::object(vec![("type", Json::string("integer"))]),
            ),
        ],
    )
}

fn render_schema(kind: &str) -> Json {
    schema(
        vec![Json::string("project_id")],
        vec![
            prop("project_id", string_prop("Project id")),
            prop(
                "output",
                string_prop("Optional workspace-relative .mp4 path"),
            ),
            prop(
                "overwrite",
                Json::object(vec![("type", Json::string("boolean"))]),
            ),
            prop(
                "options",
                Json::object(vec![
                    ("type", Json::string("object")),
                    (
                        "description",
                        Json::string(format!("Render options for a {kind} render")),
                    ),
                ]),
            ),
            prop("idempotency_key", string_prop("Optional idempotency key")),
        ],
    )
}

fn verify_schema() -> Json {
    schema(
        vec![Json::string("path")],
        vec![
            prop("path", string_prop("Workspace-relative file path")),
            prop(
                "width",
                Json::object(vec![("type", Json::string("integer"))]),
            ),
            prop(
                "height",
                Json::object(vec![("type", Json::string("integer"))]),
            ),
            prop(
                "duration_us",
                Json::object(vec![("type", Json::string("integer"))]),
            ),
            prop(
                "duration_tolerance_us",
                Json::object(vec![("type", Json::string("integer"))]),
            ),
            prop(
                "loudness_lufs",
                Json::object(vec![("type", Json::string("number"))]),
            ),
            prop(
                "grabs_us",
                Json::object(vec![
                    ("type", Json::string("array")),
                    (
                        "items",
                        Json::object(vec![("type", Json::string("integer"))]),
                    ),
                ]),
            ),
            prop(
                "require_video",
                Json::object(vec![("type", Json::string("boolean"))]),
            ),
            prop(
                "require_audio",
                Json::object(vec![("type", Json::string("boolean"))]),
            ),
        ],
    )
}

fn thumbnail_schema() -> Json {
    schema(
        vec![Json::string("path"), Json::string("at_us")],
        vec![
            prop("path", string_prop("Workspace media path")),
            prop(
                "at_us",
                Json::object(vec![
                    ("type", Json::string("integer")),
                    ("minimum", Json::from(0)),
                ]),
            ),
            prop(
                "output",
                string_prop("Optional workspace-relative .png/.jpg output"),
            ),
        ],
    )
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
        ("additionalProperties", Json::from(false)),
        ("required", Json::Array(required)),
        ("properties", Json::Object(properties)),
    ])
}

fn prop(name: &str, value: Json) -> (String, Json) {
    (name.to_string(), value)
}

fn string_prop(description: &str) -> Json {
    Json::object(vec![
        ("type", Json::string("string")),
        ("description", Json::string(description)),
    ])
}
