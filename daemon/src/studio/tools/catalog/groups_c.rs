//! Creator Mode Upgrade C generative video tool schemas.

use crate::json::Json;

use super::{bool_prop, object_prop, prop, schema, string_prop, tool};

pub(super) fn group_8() -> Vec<Json> {
    let mut tools = draft_tools();
    tools.extend(lifecycle_tools());
    tools
}

fn draft_tools() -> Vec<Json> {
    vec![
        tool(
            "studio_videogen_adapters",
            "List configured generative video adapters, models, modes and key readiness.",
            "read",
            schema(vec![], vec![]),
        ),
        tool(
            "studio_videogen_estimate",
            "Estimate cost and check spend-cap / 480p draft gate before generating video.",
            "read",
            schema(
                vec![Json::string("prompt")],
                vec![
                    prop("adapter", string_prop("xai, meta_muse, or local")),
                    prop("model", string_prop("Model name override")),
                    prop(
                        "mode",
                        string_prop(
                            "text_to_video, image_to_video, reference_to_video, pinned_frames, edit_clip, or extend_clip",
                        ),
                    ),
                    prop("prompt", string_prop("Generation prompt")),
                    prop("resolution", string_prop("480p (default), 720p, or 1080p")),
                    prop("aspect_ratio", string_prop("16:9, 9:16, or 1:1")),
                    prop(
                        "continuity",
                        object_prop("Reference images, pinned frames, seed"),
                    ),
                ],
            ),
        ),
        tool(
            "studio_videogen_draft",
            "Submit a spend-capped 480p fast-draft generative B-roll / extend job.",
            "pay",
            schema(
                vec![Json::string("prompt")],
                vec![
                    prop("adapter", string_prop("xai, meta_muse, or local")),
                    prop("model", string_prop("Model name override")),
                    prop("mode", string_prop("Generation mode")),
                    prop("prompt", string_prop("Generation prompt")),
                    prop("continuity", object_prop("Continuity anchors and seed")),
                    prop(
                        "contains_ai_face",
                        bool_prop("Set true if human face requested"),
                    ),
                ],
            ),
        ),
    ]
}

fn lifecycle_tools() -> Vec<Json> {
    vec![
        tool(
            "studio_videogen_promote",
            "Promote an approved 480p draft job to 720p/1080p with explicit confirmation.",
            "pay",
            schema(
                vec![Json::string("job_id"), Json::string("confirmed")],
                vec![
                    prop("job_id", string_prop("Completed 480p draft job id")),
                    prop("resolution", string_prop("720p or 1080p")),
                    prop(
                        "confirmed",
                        bool_prop("Must be true to authorize paid upscale"),
                    ),
                ],
            ),
        ),
        tool(
            "studio_videogen_status",
            "Fetch status, cache hit, estimate, and synthetic provenance for a videogen job.",
            "read",
            schema(
                vec![Json::string("job_id")],
                vec![prop("job_id", string_prop("Videogen job id"))],
            ),
        ),
        tool(
            "studio_videogen_cancel",
            "Cancel an active generative video job.",
            "write",
            schema(
                vec![Json::string("job_id")],
                vec![prop("job_id", string_prop("Videogen job id"))],
            ),
        ),
    ]
}
