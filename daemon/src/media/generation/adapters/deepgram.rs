//! Deepgram adapter: pre-recorded listen transcription (language, diarization)
//! and Aura text-to-speech.

use crate::json::Json;

use super::http::{encode_query, error_detail, json_request};
use super::{
    AdapterContext, MediaAdapter, PollOutcome, ProviderOutput, RemoteHandle, SubmitOutcome,
};
use crate::media::generation::error::{GenError, map_status};
use crate::media::generation::types::{GenerationRequest, Operation};

pub struct DeepgramAdapter;

fn base<'a>(ctx: &'a AdapterContext<'_>) -> &'a str {
    &ctx.base_url
}

fn headers(ctx: &AdapterContext<'_>) -> Vec<(String, String)> {
    let mut out = vec![("Content-Type".to_string(), "application/json".to_string())];
    if !ctx.api_key.is_empty() {
        out.push((
            "Authorization".to_string(),
            format!("Token {}", ctx.api_key),
        ));
    }
    out
}

impl MediaAdapter for DeepgramAdapter {
    fn id(&self) -> &'static str {
        "deepgram"
    }

    fn check(&self, ctx: &AdapterContext<'_>) -> Result<Json, GenError> {
        let url = format!("{}/projects", base(ctx));
        let (_, _, reply) = json_request(ctx, "GET", &url, headers(ctx), None)?;
        let count = reply
            .get("projects")
            .and_then(Json::as_array)
            .map(<[Json]>::len)
            .unwrap_or(0);
        Ok(Json::object(vec![
            ("provider", Json::string("deepgram")),
            ("projects", Json::from(count)),
        ]))
    }

    fn submit(
        &self,
        request: &GenerationRequest,
        ctx: &AdapterContext<'_>,
    ) -> Result<SubmitOutcome, GenError> {
        match request.operation {
            Operation::Transcribe | Operation::SpeechRecognize => listen(request, ctx),
            Operation::Speak => speak(request, ctx),
            other => Err(GenError::invalid(
                "operation_not_supported",
                format!("Deepgram adapter does not handle {}", other.as_str()),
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
            "Deepgram requests complete synchronously",
        ))
    }

    fn cancel(&self, _handle: &RemoteHandle, _ctx: &AdapterContext<'_>) -> Result<(), GenError> {
        Err(GenError::new(
            409,
            "cancel_not_supported",
            "Deepgram synchronous audio requests cannot be cancelled",
        ))
    }

    fn download(
        &self,
        _output: &ProviderOutput,
        _ctx: &AdapterContext<'_>,
    ) -> Result<Vec<u8>, GenError> {
        Err(GenError::invalid(
            "operation_not_supported",
            "Deepgram adapter returns its output inline",
        ))
    }
}

fn listen(
    request: &GenerationRequest,
    ctx: &AdapterContext<'_>,
) -> Result<SubmitOutcome, GenError> {
    let input = request
        .audio
        .as_ref()
        .ok_or_else(|| GenError::invalid("audio_required", "Deepgram transcription needs audio"))?;
    let url = listen_url(request, ctx)?;
    let mut request_headers = vec![("Content-Type".to_string(), input.mime.clone())];
    if !ctx.api_key.is_empty() {
        request_headers.push((
            "Authorization".to_string(),
            format!("Token {}", ctx.api_key),
        ));
    }
    let (status, response_headers, raw) =
        super::http::raw_request(ctx, "POST", &url, request_headers, input.bytes.clone())?;
    if !(200..300).contains(&status) {
        return Err(map_status(
            status,
            "Deepgram",
            &String::from_utf8_lossy(&raw),
            &response_headers,
        ));
    }
    let reply = crate::json::parse(&String::from_utf8_lossy(&raw)).map_err(|_| {
        GenError::new(
            502,
            "provider_invalid_response",
            "Deepgram returned non-JSON",
        )
    })?;
    listen_output(&reply)
}

fn listen_url(request: &GenerationRequest, ctx: &AdapterContext<'_>) -> Result<String, GenError> {
    let model = request
        .model
        .as_deref()
        .ok_or_else(|| GenError::invalid("model_required", "model is required"))?;
    let mut url = format!(
        "{}/listen?model={}&smart_format=true&punctuate=true&utterances=true",
        base(ctx),
        encode_query(model)
    );
    if request.diarize || request.speakers.is_some() {
        url.push_str("&diarize=true");
    }
    if let Some(speakers) = request.speakers {
        url.push_str(&format!("&speakers={speakers}"));
    }
    if let Some(language) = request.language.as_deref() {
        if language.eq_ignore_ascii_case("auto") {
            url.push_str("&detect_language=true");
        } else {
            url.push_str(&format!("&language={}", encode_query(language)));
        }
    }
    Ok(url)
}

fn listen_output(reply: &Json) -> Result<SubmitOutcome, GenError> {
    let text = transcript_text(reply);
    if text.trim().is_empty() {
        return Err(GenError::new(
            502,
            "generation_missing_output",
            "Deepgram returned an empty transcript",
        ));
    }
    Ok(SubmitOutcome::Completed(ProviderOutput {
        text: Some(text),
        provider_job_id: reply
            .get("metadata")
            .and_then(|meta| meta.get("request_id"))
            .and_then(Json::as_str)
            .map(str::to_string),
        duration_s: reply
            .get("metadata")
            .and_then(|meta| meta.get("duration"))
            .and_then(Json::as_f64),
        usage: reply.get("metadata").cloned().unwrap_or(Json::Null),
        ..ProviderOutput::default()
    }))
}

fn transcript_text(reply: &Json) -> String {
    if let Some(utterances) = reply
        .get("results")
        .and_then(|results| results.get("utterances"))
        .and_then(Json::as_array)
        && !utterances.is_empty()
    {
        return utterances
            .iter()
            .map(|utterance| {
                let speaker = utterance.get("speaker").and_then(Json::as_u64);
                let text = utterance
                    .get("transcript")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .trim();
                match speaker {
                    Some(id) => format!("Speaker {id}: {text}"),
                    None => text.to_string(),
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
    reply
        .get("results")
        .and_then(|results| results.get("channels"))
        .and_then(Json::as_array)
        .and_then(|channels| channels.first())
        .and_then(|channel| channel.get("alternatives"))
        .and_then(Json::as_array)
        .and_then(|alternatives| alternatives.first())
        .and_then(|alternative| alternative.get("transcript"))
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string()
}

fn speak(request: &GenerationRequest, ctx: &AdapterContext<'_>) -> Result<SubmitOutcome, GenError> {
    let model = request
        .voice
        .as_deref()
        .or(request.model.as_deref())
        .ok_or_else(|| {
            GenError::invalid("model_required", "Deepgram speech needs a voice model id")
        })?;
    if request.prompt.trim().is_empty() {
        return Err(GenError::invalid(
            "text_required",
            "speech needs non-empty text",
        ));
    }
    let url = format!(
        "{}/speak?model={}&encoding=mp3",
        base(ctx),
        encode_query(model)
    );
    let body = Json::object(vec![("text", Json::string(&request.prompt))]);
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
            "Deepgram",
            &String::from_utf8_lossy(&bytes),
            &response_headers,
        ));
    }
    let _ = error_detail(&Json::Null);
    Ok(SubmitOutcome::Completed(ProviderOutput {
        inline_bytes: Some(bytes),
        mime_hint: Some("audio/mpeg".to_string()),
        ..ProviderOutput::default()
    }))
}
