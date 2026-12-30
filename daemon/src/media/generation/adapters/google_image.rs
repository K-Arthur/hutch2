//! Google image generation, editing and understanding helpers.

use crate::json::Json;

use super::AdapterContext;
use super::google::{base, generate_content, headers, model_path, part_inline, reply_text};
use super::http::json_request;
use super::{ProviderOutput, SubmitOutcome};
use crate::media::generation::error::GenError;
use crate::media::generation::types::GenerationRequest;

fn reply_image(reply: &Json) -> Option<(String, String)> {
    let parts = reply
        .get("candidates")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .and_then(|candidate| candidate.get("content"))
        .and_then(|content| content.get("parts"))
        .and_then(Json::as_array)?;
    parts.iter().find_map(part_inline)
}

fn image_config(request: &GenerationRequest) -> Option<Json> {
    let aspect = request.aspect_ratio.clone()?;
    Some(Json::object(vec![(
        "imageConfig",
        Json::object(vec![("aspectRatio", Json::string(aspect))]),
    )]))
}

pub(super) fn image_generate(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    if model.to_ascii_lowercase().contains("imagen") {
        return imagen_submit(request, model, ctx);
    }
    let generation_config = generation_config(request);
    let body = Json::object(vec![
        (
            "contents",
            Json::Array(vec![Json::object(vec![(
                "parts",
                Json::Array(vec![Json::object(vec![(
                    "text",
                    Json::string(&request.prompt),
                )])]),
            )])]),
        ),
        ("generationConfig", Json::Object(generation_config)),
    ]);
    let reply = generate_content(ctx, model, &body)?;
    image_from_reply(&reply)
}

fn imagen_submit(
    request: &GenerationRequest,
    model: &str,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let mut parameters = vec![("sampleCount".to_string(), Json::from(1))];
    if let Some(ratio) = &request.aspect_ratio {
        parameters.push(("aspectRatio".to_string(), Json::string(ratio)));
    }
    let body = Json::object(vec![
        (
            "instances",
            Json::Array(vec![Json::object(vec![(
                "prompt",
                Json::string(&request.prompt),
            )])]),
        ),
        ("parameters", Json::Object(parameters)),
    ]);
    let url = format!("{}/{}:predict", base(ctx), model_path(model));
    let (_, _, reply) = json_request(ctx, "POST", &url, headers(ctx), Some(&body))?;
    let prediction = reply
        .get("predictions")
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .ok_or_else(|| {
            GenError::new(
                502,
                "generation_missing_output",
                "Imagen returned no prediction",
            )
        })?;
    let mime = prediction
        .get("mimeType")
        .and_then(Json::as_str)
        .unwrap_or("image/png")
        .to_string();
    let data = prediction
        .get("bytesBase64Encoded")
        .and_then(Json::as_str)
        .ok_or_else(|| {
            GenError::new(
                502,
                "generation_missing_output",
                "Imagen returned no image data",
            )
        })?;
    Ok(SubmitOutcome::Completed(ProviderOutput {
        inline_base64: Some(data.to_string()),
        mime_hint: Some(mime),
        ..ProviderOutput::default()
    }))
}

fn generation_config(request: &GenerationRequest) -> Vec<(String, Json)> {
    let mut config: Vec<(String, Json)> = vec![(
        "responseModalities".to_string(),
        Json::Array(vec![Json::string("TEXT"), Json::string("IMAGE")]),
    )];
    if let Some(image_config) = image_config(request)
        && let Json::Object(entries) = image_config
    {
        config.extend(entries);
    }
    config
}

pub(super) fn image_edit(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let input = request.input_image.as_ref().ok_or_else(|| {
        GenError::invalid(
            "input_image_required",
            "Google image edit needs input_image",
        )
    })?;
    let mut parts = vec![Json::object(vec![("text", Json::string(&request.prompt))])];
    for image in request
        .reference_images
        .iter()
        .chain(std::iter::once(input))
    {
        parts.push(Json::object(vec![(
            "inlineData",
            Json::object(vec![
                ("mimeType", Json::string(&image.mime)),
                (
                    "data",
                    Json::string(crate::provider::image::encode_base64(&image.bytes)),
                ),
            ]),
        )]));
    }
    let mut config: Vec<(String, Json)> = vec![(
        "responseModalities".to_string(),
        Json::Array(vec![Json::string("TEXT"), Json::string("IMAGE")]),
    )];
    if let Some(image_config) = image_config(request)
        && let Json::Object(entries) = image_config
    {
        config.extend(entries);
    }
    let body = Json::object(vec![
        (
            "contents",
            Json::Array(vec![Json::object(vec![("parts", Json::Array(parts))])]),
        ),
        ("generationConfig", Json::Object(config)),
    ]);
    let reply = generate_content(ctx, model, &body)?;
    image_from_reply(&reply)
}

fn image_from_reply(reply: &Json) -> Result<SubmitOutcome, GenError> {
    let Some((mime, data)) = reply_image(reply) else {
        return Err(GenError::new(
            502,
            "generation_missing_output",
            "Gemini returned no image part",
        ));
    };
    Ok(SubmitOutcome::Completed(ProviderOutput {
        inline_base64: Some(data),
        mime_hint: Some(mime),
        usage: reply.get("usageMetadata").cloned().unwrap_or(Json::Null),
        ..ProviderOutput::default()
    }))
}

pub(super) fn image_understand(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let input = request.input_image.as_ref().ok_or_else(|| {
        GenError::invalid(
            "input_image_required",
            "Google image understanding needs input_image",
        )
    })?;
    let prompt = if request.prompt.is_empty() {
        "Describe this image."
    } else {
        request.prompt.as_str()
    };
    let body = Json::object(vec![(
        "contents",
        Json::Array(vec![Json::object(vec![(
            "parts",
            Json::Array(vec![
                Json::object(vec![("text", Json::string(prompt))]),
                Json::object(vec![(
                    "inlineData",
                    Json::object(vec![
                        ("mimeType", Json::string(&input.mime)),
                        (
                            "data",
                            Json::string(crate::provider::image::encode_base64(&input.bytes)),
                        ),
                    ]),
                )]),
            ]),
        )])]),
    )]);
    let reply = generate_content(ctx, model, &body)?;
    let text = reply_text(&reply);
    if text.trim().is_empty() {
        return Err(GenError::new(
            502,
            "generation_missing_output",
            "Gemini returned no text",
        ));
    }
    Ok(SubmitOutcome::Completed(ProviderOutput::from_text(text)))
}
