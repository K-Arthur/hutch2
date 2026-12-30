//! ComfyUI API-format workflow validation.

use crate::json::Json;

use crate::media::generation::error::GenError;

const MAX_WORKFLOW_NODES: usize = 300;
const MAX_WORKFLOW_BYTES: usize = 256 * 1024;

pub(crate) fn validate_workflow(workflow: &Json) -> Result<(), GenError> {
    let entries = workflow
        .as_object()
        .ok_or_else(|| GenError::invalid("invalid_workflow", "workflow must be a JSON object"))?;
    let encoded_len = workflow.to_string().len();
    if encoded_len == 0 || encoded_len > MAX_WORKFLOW_BYTES {
        return Err(GenError::invalid(
            "invalid_workflow",
            format!("workflow exceeds {MAX_WORKFLOW_BYTES} bytes"),
        ));
    }
    let mut node_count = 0usize;
    let mut has_output = false;
    for (key, value) in entries {
        if key == "_meta" || key.starts_with('_') {
            continue;
        }
        has_output = validate_node(key, value)? || has_output;
        node_count += 1;
        if node_count > MAX_WORKFLOW_NODES {
            return Err(GenError::invalid(
                "invalid_workflow",
                format!("workflow exceeds {MAX_WORKFLOW_NODES} nodes"),
            ));
        }
    }
    if node_count == 0 {
        return Err(GenError::invalid(
            "invalid_workflow",
            "workflow has no nodes",
        ));
    }
    if !has_output {
        return Err(GenError::invalid(
            "invalid_workflow",
            "workflow has no output node (SaveImage, PreviewImage, SaveAudio, SaveVideo, VHS_VideoCombine or similar)",
        ));
    }
    Ok(())
}

fn validate_node(key: &str, value: &Json) -> Result<bool, GenError> {
    if key.is_empty()
        || key.len() > 64
        || !key
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
    {
        return Err(GenError::invalid(
            "invalid_workflow",
            format!("workflow node id {key} is malformed"),
        ));
    }
    let class_type = value
        .get("class_type")
        .and_then(Json::as_str)
        .ok_or_else(|| {
            GenError::invalid("invalid_workflow", format!("node {key} has no class_type"))
        })?;
    if class_type.trim().is_empty() || class_type.len() > 120 {
        return Err(GenError::invalid(
            "invalid_workflow",
            format!("node {key} class_type is malformed"),
        ));
    }
    let inputs = value
        .get("inputs")
        .and_then(Json::as_object)
        .ok_or_else(|| {
            GenError::invalid(
                "invalid_workflow",
                format!("node {key} has no inputs object"),
            )
        })?;
    if class_type.to_ascii_lowercase().contains("load") {
        validate_load_inputs(key, inputs)?;
    }
    Ok(is_output_node_class(class_type))
}

fn validate_load_inputs(key: &str, inputs: &[(String, Json)]) -> Result<(), GenError> {
    for (input_name, input_value) in inputs {
        let Some(text) = input_value.as_str() else {
            continue;
        };
        if text.contains("..")
            || text.starts_with('/')
            || text.starts_with('\\')
            || text.contains("://")
            || text.contains("file:")
        {
            return Err(GenError::invalid(
                "invalid_workflow",
                format!("node {key}.{input_name} references a disallowed path"),
            ));
        }
    }
    Ok(())
}

pub(super) fn is_output_node_class(class_type: &str) -> bool {
    let lower = class_type.to_ascii_lowercase();
    lower.contains("save")
        || lower.contains("preview")
        || class_type == "VHS_VideoCombine"
        || lower.contains("output")
}
