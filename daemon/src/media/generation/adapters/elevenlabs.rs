//! ElevenLabs adapter: streaming text-to-speech, Scribe transcription and
//! Music generation with duration and instrumental controls.

use crate::json::Json;

use super::http::{Multipart, encode_path_segment, json_request, stream_request};
use super::{
    AdapterContext, MediaAdapter, PollOutcome, ProviderOutput, RemoteHandle, SubmitOutcome,
};
use crate::media::generation::error::{GenError, map_status};
use crate::media::generation::types::{GenerationRequest, Operation};

const DEFAULT_VOICE: &str = "21m00Tcm4TlvDq8ikWAM";

pub struct ElevenLabsAdapter;

fn base<'a>(ctx: &'a AdapterContext<'_>) -> &'a str {
    &ctx.base_url
}

fn headers(ctx: &AdapterContext<'_>) -> Vec<(String, String)> {
    let mut out = vec![("Content-Type".to_string(), "application/json".to_string())];
    if !ctx.api_key.is_empty() {
        out.push(("xi-api-key".to_string(), ctx.api_key.clone()));
    }
    out
}

fn auth_only(ctx: &AdapterContext<'_>) -> Vec<(String, String)> {
    if ctx.api_key.is_empty() {
        Vec::new()
    } else {
        vec![("xi-api-key".to_string(), ctx.api_key.clone())]
    }
}

impl MediaAdapter for ElevenLabsAdapter {
    fn id(&self) -> &'static str {
        "elevenlabs"
    }

    fn check(&self, ctx: &AdapterContext<'_>) -> Result<Json, GenError> {
        let url = format!("{}/user", base(ctx));
        let (_, _, reply) = json_request(ctx, "GET", &url, headers(ctx), None)?;
        let subscription = reply.get("subscription").unwrap_or(&reply);
        Ok(Json::object(vec![
            ("provider", Json::string("elevenlabs")),
            (
                "tier",
                Json::from(
                    subscription
                        .get("tier")
                        .and_then(Json::as_str)
                        .map(str::to_string),
                ),
            ),
            (
                "character_count",
                Json::from(subscription.get("character_count").and_then(Json::as_u64)),
            ),
            (
                "character_limit",
                Json::from(subscription.get("character_limit").and_then(Json::as_u64)),
            ),
        ]))
    }

    fn submit(
        &self,
        request: &GenerationRequest,
        ctx: &AdapterContext<'_>,
    ) -> Result<SubmitOutcome, GenError> {
        match request.operation {
            Operation::Speak => speak(request, ctx),
            Operation::Transcribe | Operation::SpeechRecognize => transcribe(request, ctx),
            Operation::MusicGenerate => music(request, ctx),
            other => Err(GenError::invalid(
                "operation_not_supported",
                format!("ElevenLabs adapter does not handle {}", other.as_str()),
            )),
        }
    }

    fn poll(
        &self,
        _handle: &RemoteHandle,
        _request: &GenerationRequest,
        _ctx: &AdapterContext<'_>,
    ) -> Result<PollOutcome, GenError> {
        Err(GenError::invalid(
            "operation_not_supported",
            "ElevenLabs requests complete synchronously",
        ))
    }

    fn cancel(&self, _handle: &RemoteHandle, _ctx: &AdapterContext<'_>) -> Result<(), GenError> {
        Err(GenError::new(
            409,
            "cancel_not_supported",
            "ElevenLabs synchronous audio requests cannot be cancelled",
        ))
    }

    fn download(
        &self,
        _output: &ProviderOutput,
        _ctx: &AdapterContext<'_>,
    ) -> Result<Vec<u8>, GenError> {
        Err(GenError::invalid(
            "operation_not_supported",
            "ElevenLabs adapter returns its output inline",
        ))
    }
}

fn speak(request: &GenerationRequest, ctx: &AdapterContext<'_>) -> Result<SubmitOutcome, GenError> {
    if request.prompt.trim().is_empty() {
        return Err(GenError::invalid(
            "text_required",
            "speech needs non-empty text",
        ));
    }
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let voice = request.voice.as_deref().unwrap_or(DEFAULT_VOICE);
    let url = format!(
        "{}/text-to-speech/{}/stream?output_format=mp3_44100_128",
        base(ctx),
        encode_path_segment(voice)
    );
    let mut fields = vec![
        ("text", Json::string(&request.prompt)),
        ("model_id", Json::string(model)),
    ];
    if let Some(language) = request.language.as_deref() {
        fields.push(("language_code", Json::string(language)));
    }
    let body = Json::object(fields).to_string().into_bytes();
    let bytes = stream_request(
        ctx,
        "POST",
        &url,
        {
            let mut headers = auth_only(ctx);
            headers.push(("Content-Type".to_string(), "application/json".to_string()));
            headers
        },
        Some(body),
    )?;
    Ok(SubmitOutcome::Completed(ProviderOutput {
        inline_bytes: Some(bytes),
        mime_hint: Some("audio/mpeg".to_string()),
        ..ProviderOutput::default()
    }))
}

fn transcribe(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let (content_type, bytes) = transcribe_multipart(request)?;
    let url = format!("{}/speech-to-text", base(ctx));
    let mut request_headers = auth_only(ctx);
    request_headers.push(("Content-Type".to_string(), content_type));
    let (status, response_headers, raw) =
        super::http::raw_request(ctx, "POST", &url, request_headers, bytes)?;
    if !(200..300).contains(&status) {
        return Err(map_status(
            status,
            "ElevenLabs",
            &String::from_utf8_lossy(&raw),
            &response_headers,
        ));
    }
    let reply = crate::json::parse(&String::from_utf8_lossy(&raw)).map_err(|_| {
        GenError::new(
            502,
            "provider_invalid_response",
            "ElevenLabs returned non-JSON",
        )
    })?;
    transcribe_output(&reply)
}

fn transcribe_multipart(request: &GenerationRequest) -> Result<(String, Vec<u8>), GenError> {
    let input = request.audio.as_ref().ok_or_else(|| {
        GenError::invalid("audio_required", "ElevenLabs transcription needs audio")
    })?;
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let mut multipart = Multipart::new().field("model_id", model).file(
        "file",
        &format!("audio.{}", input.extension),
        &input.mime,
        &input.bytes,
    );
    if let Some(language) = request.language.as_deref() {
        multipart = multipart.field("language_code", language);
    }
    if request.diarize || request.speakers.is_some() {
        multipart = multipart.field("diarize", "true");
    }
    Ok(multipart.finish())
}

fn transcribe_output(reply: &Json) -> Result<SubmitOutcome, GenError> {
    let text = transcript_text(reply);
    if text.trim().is_empty() {
        return Err(GenError::new(
            502,
            "generation_missing_output",
            "ElevenLabs returned an empty transcript",
        ));
    }
    Ok(SubmitOutcome::Completed(ProviderOutput {
        text: Some(text),
        provider_job_id: reply
            .get("transcription_id")
            .and_then(Json::as_str)
            .map(str::to_string),
        duration_s: reply.get("audio_duration_secs").and_then(Json::as_f64),
        usage: Json::object(vec![(
            "language_code",
            Json::from(
                reply
                    .get("language_code")
                    .and_then(Json::as_str)
                    .map(str::to_string),
            ),
        )]),
        ..ProviderOutput::default()
    }))
}

fn transcript_text(reply: &Json) -> String {
    if let Some(words) = reply.get("words").and_then(Json::as_array)
        && words.iter().any(|word| word.get("speaker_id").is_some())
    {
        let mut lines: Vec<String> = Vec::new();
        let mut current_speaker: Option<String> = None;
        let mut current_text: Vec<String> = Vec::new();
        for word in words {
            let speaker = word
                .get("speaker_id")
                .and_then(Json::as_str)
                .map(str::to_string);
            let text = word.get("text").and_then(Json::as_str).unwrap_or("");
            if speaker != current_speaker && !current_text.is_empty() {
                if let Some(id) = current_speaker.take() {
                    lines.push(format!("Speaker {id}: {}", current_text.join(" ").trim()));
                }
                current_text.clear();
            }
            if current_speaker.is_none() {
                current_speaker = speaker;
            }
            if !text.trim().is_empty() {
                current_text.push(text.trim().to_string());
            }
        }
        if let Some(id) = current_speaker
            && !current_text.is_empty()
        {
            lines.push(format!("Speaker {id}: {}", current_text.join(" ").trim()));
        }
        if !lines.is_empty() {
            return lines.join("\n");
        }
    }
    reply
        .get("text")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

fn music(request: &GenerationRequest, ctx: &AdapterContext<'_>) -> Result<SubmitOutcome, GenError> {
    if request.prompt.trim().is_empty() {
        return Err(GenError::invalid(
            "prompt_required",
            "music generation needs a prompt",
        ));
    }
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let duration_ms = request
        .duration_s
        .map(|seconds| seconds.saturating_mul(1000))
        .unwrap_or(30_000)
        .min(300_000);
    let body = Json::object(vec![
        ("prompt", Json::string(&request.prompt)),
        ("music_length_ms", Json::from(duration_ms)),
        ("model_id", Json::string(model)),
        (
            "force_instrumental",
            Json::from(request.instrumental.unwrap_or(false)),
        ),
    ]);
    let url = format!("{}/music?output_format=mp3_44100_128", base(ctx));
    let (status, response_headers, bytes) = super::http::raw_request(
        ctx,
        "POST",
        &url,
        headers(ctx),
        body.to_string().into_bytes(),
    )?;
    if !(200..300).contains(&status) {
        return Err(map_status(
            status,
            "ElevenLabs",
            &String::from_utf8_lossy(&bytes),
            &response_headers,
        ));
    }
    Ok(SubmitOutcome::Completed(ProviderOutput {
        inline_bytes: Some(bytes),
        mime_hint: Some("audio/mpeg".to_string()),
        duration_s: Some(duration_ms as f64 / 1000.0),
        ..ProviderOutput::default()
    }))
}
