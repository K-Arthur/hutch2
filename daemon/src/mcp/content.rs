//! MCP content normalization: text, images, audio and resource blobs.
//!
//! Images become validated Phase 1 `ContentBlock::Image` blocks. Binary media
//! (images, audio, resource blobs) is also written under
//! `<workspace>/.hutch/artifacts/mcp/<server>/<sha256>.<ext>` with an explicit
//! text reference. Unknown or disabled content is reported, never dropped.

use std::path::Path;

use crate::json::Json;
use crate::provider::image::ImageBlock;
use crate::provider::multimodal::ContentBlock;
use crate::sha256::sha256_hex;

use super::config::ContentPolicy;

pub const MAX_AUDIO_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_RESOURCE_BYTES: usize = 16 * 1024 * 1024;

pub struct McpCallResult {
    pub text: String,
    pub blocks: Vec<ContentBlock>,
    pub artifacts: Vec<SavedArtifact>,
    pub is_error: bool,
    pub provider_cost_usd: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct SavedArtifact {
    pub path: String,
    pub reference: String,
    pub mime: String,
    pub bytes: usize,
    pub sha256: String,
}

pub struct ParseOptions<'a> {
    pub server: &'a str,
    pub tool: &'a str,
    pub workspace: Option<&'a Path>,
    pub content: ContentPolicy,
    pub max_output_bytes: usize,
}

struct Builder<'a> {
    opts: &'a ParseOptions<'a>,
    parts: Vec<String>,
    blocks: Vec<ContentBlock>,
    artifacts: Vec<SavedArtifact>,
}

/// Parse one `tools/call` result object into text, content blocks and saved
/// media artifact references.
pub fn parse_call_result(result: &Json, opts: &ParseOptions<'_>) -> Result<McpCallResult, String> {
    let is_error = result
        .get("isError")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    let mut builder = Builder {
        opts,
        parts: Vec::new(),
        blocks: Vec::new(),
        artifacts: Vec::new(),
    };
    if let Some(content) = result.get("content").and_then(Json::as_array) {
        for item in content {
            builder.item(item)?;
        }
    }
    if builder.parts.is_empty()
        && builder.blocks.is_empty()
        && let Some(structured) = result.get("structuredContent")
    {
        let text = structured.to_string();
        builder.push_text(&text);
    }
    let provider_cost_usd = result
        .get("structuredContent")
        .and_then(|value| value.get("cost_usd"))
        .and_then(Json::as_f64)
        .or_else(|| {
            result
                .get("_meta")
                .and_then(|value| value.get("cost_usd"))
                .and_then(Json::as_f64)
        });
    let text = cap_text(builder.parts.join("\n"), opts.max_output_bytes);
    Ok(McpCallResult {
        text,
        blocks: builder.blocks,
        artifacts: builder.artifacts,
        is_error,
        provider_cost_usd,
    })
}

impl Builder<'_> {
    fn item(&mut self, item: &Json) -> Result<(), String> {
        match item.get("type").and_then(Json::as_str).unwrap_or("") {
            "text" => {
                if let Some(text) = item.get("text").and_then(Json::as_str) {
                    self.push_text(text);
                }
            }
            "image" => self.image(item)?,
            "audio" => self.audio(item)?,
            "resource" => self.resource(item)?,
            other => self.notice(&format!("[unsupported MCP content type: {other}]")),
        }
        Ok(())
    }

    fn push_text(&mut self, text: &str) {
        self.parts.push(text.to_string());
        self.blocks.push(ContentBlock::text(text));
    }

    fn notice(&mut self, text: &str) {
        self.push_text(text);
    }

    fn image(&mut self, item: &Json) -> Result<(), String> {
        let mime = item
            .get("mimeType")
            .or_else(|| item.get("mime"))
            .and_then(Json::as_str)
            .ok_or_else(|| "image_unsupported: MCP image has no mimeType".to_string())?;
        let data = item
            .get("data")
            .and_then(Json::as_str)
            .ok_or_else(|| "image_invalid: MCP image has no data".to_string())?;
        let alt = item.get("alt").and_then(Json::as_str);
        let image = ImageBlock::from_base64(mime, data, alt)?;
        let bytes = decode_base64(&image.data_base64)?;
        let saved = self.save("image", &image.mime, &bytes)?;
        self.parts.push(image.marker());
        self.describe_saved("image", &saved, true);
        if self.opts.content.images {
            self.blocks.push(ContentBlock::Image(image));
        } else {
            self.notice(&format!(
                "[image content disabled by MCP config: {}]",
                self.opts.server
            ));
        }
        Ok(())
    }

    fn audio(&mut self, item: &Json) -> Result<(), String> {
        let mime = item
            .get("mimeType")
            .or_else(|| item.get("mime"))
            .and_then(Json::as_str)
            .ok_or_else(|| "audio_invalid: MCP audio has no mimeType".to_string())?;
        let mime = normalize_mime(mime)?;
        if !mime.starts_with("audio/") {
            return Err(format!("audio_unsupported: MCP content MIME {mime}"));
        }
        let data = item
            .get("data")
            .and_then(Json::as_str)
            .ok_or_else(|| "audio_invalid: MCP audio has no data".to_string())?;
        let bytes = decode_base64(strip_data_uri(data))?;
        if bytes.len() > MAX_AUDIO_BYTES {
            return Err(format!(
                "audio_too_large: {} bytes exceeds {MAX_AUDIO_BYTES}",
                bytes.len()
            ));
        }
        if !self.opts.content.audio {
            self.notice(&format!(
                "[audio content disabled by MCP config: {} mime={} bytes={}]",
                self.opts.server,
                mime,
                bytes.len()
            ));
            return Ok(());
        }
        let saved = self.save("audio", &mime, &bytes)?;
        self.describe_saved("audio", &saved, false);
        Ok(())
    }

    fn resource(&mut self, item: &Json) -> Result<(), String> {
        let resource = item
            .get("resource")
            .ok_or_else(|| "image_invalid: MCP resource has no object".to_string())?;
        let mime = resource
            .get("mimeType")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_string();
        if let Some(text) = resource.get("text").and_then(Json::as_str) {
            self.push_text(text);
            return Ok(());
        }
        let Some(blob) = resource.get("blob").and_then(Json::as_str) else {
            self.notice(&format!("[unsupported MCP resource content type: {mime}]"));
            return Ok(());
        };
        let normalized = normalize_mime(&mime).unwrap_or_else(|_| mime.to_ascii_lowercase());
        if normalized.starts_with("image/") {
            let image = ImageBlock::from_base64(&normalized, blob, None)?;
            let bytes = decode_base64(&image.data_base64)?;
            let saved = self.save("image", &image.mime, &bytes)?;
            self.parts.push(image.marker());
            self.describe_saved("image", &saved, true);
            if self.opts.content.images {
                self.blocks.push(ContentBlock::Image(image));
            } else {
                self.notice(&format!(
                    "[image content disabled by MCP config: {}]",
                    self.opts.server
                ));
            }
            return Ok(());
        }
        if normalized.starts_with("audio/") {
            return self.audio(&Json::object(vec![
                ("mimeType", Json::string(&normalized)),
                ("data", Json::string(blob)),
            ]));
        }
        let bytes = decode_base64(strip_data_uri(blob))?;
        if bytes.len() > MAX_RESOURCE_BYTES {
            return Err(format!(
                "resource_too_large: {} bytes exceeds {MAX_RESOURCE_BYTES}",
                bytes.len()
            ));
        }
        let saved = self.save("resource", &normalized, &bytes)?;
        self.describe_saved("resource", &saved, false);
        Ok(())
    }

    fn save(
        &mut self,
        kind: &str,
        mime: &str,
        bytes: &[u8],
    ) -> Result<Option<SavedArtifact>, String> {
        let sha256 = sha256_hex(bytes);
        let Some(workspace) = self.opts.workspace else {
            return Ok(None);
        };
        let ext = extension_for(mime, kind);
        let relative = format!(
            ".hutch/artifacts/mcp/{}/{}.{}",
            self.opts.server, sha256, ext
        );
        let path = workspace.join(&relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create artifact folder: {error}"))?;
        }
        if !path.exists() {
            let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
            std::fs::write(&temporary, bytes)
                .map_err(|error| format!("cannot write MCP artifact: {error}"))?;
            std::fs::rename(&temporary, &path)
                .map_err(|error| format!("cannot place MCP artifact: {error}"))?;
        }
        let artifact = SavedArtifact {
            path: path.to_string_lossy().to_string(),
            reference: relative,
            mime: mime.to_string(),
            bytes: bytes.len(),
            sha256,
        };
        self.artifacts.push(artifact.clone());
        Ok(Some(artifact))
    }

    fn describe_saved(&mut self, kind: &str, saved: &Option<SavedArtifact>, marker: bool) {
        let reference = match saved {
            Some(artifact) => format!(
                "{} artifact path={} mime={} bytes={} sha256={}",
                kind, artifact.reference, artifact.mime, artifact.bytes, artifact.sha256
            ),
            None => format!(
                "{} artifact not saved (no workspace) tool={}",
                kind, self.opts.tool
            ),
        };
        if marker {
            self.parts.push(format!("[{reference}]"));
        } else {
            let line = format!("[{reference}]");
            self.push_text(&line);
        }
    }
}

fn normalize_mime(mime: &str) -> Result<String, String> {
    let normalized = mime.trim().to_ascii_lowercase();
    if normalized.is_empty() || !normalized.contains('/') || normalized.contains(['\r', '\n', '\0'])
    {
        return Err(format!("audio_invalid: malformed MIME {mime:?}"));
    }
    Ok(normalized)
}

fn extension_for(mime: &str, kind: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/mp4" | "audio/m4a" => "m4a",
        "audio/ogg" => "ogg",
        "audio/webm" => "webm",
        "audio/flac" => "flac",
        "application/json" => "json",
        "text/plain" | "text/markdown" => "txt",
        _ if kind == "image" => "img",
        _ if kind == "audio" => "audio",
        _ => "bin",
    }
}

fn cap_text(text: String, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text;
    }
    let mut cut = max_bytes;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!(
        "{}\n[truncated: kept={} of {} bytes]",
        &text[..cut],
        cut,
        text.len()
    )
}

fn strip_data_uri(data: &str) -> &str {
    let trimmed = data.trim();
    if trimmed.starts_with("data:")
        && let Some((_, payload)) = trimmed.split_once(',')
    {
        return payload;
    }
    trimmed
}

pub fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let bytes: Vec<u8> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if !bytes.len().is_multiple_of(4) {
        return Err("base64_invalid: length must be a multiple of 4".to_string());
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let mut values = [0u8; 4];
        let pad = chunk.iter().filter(|byte| **byte == b'=').count();
        if pad > 2 {
            return Err("base64_invalid: invalid padding".to_string());
        }
        for (index, byte) in chunk.iter().enumerate() {
            values[index] = if *byte == b'=' {
                0
            } else {
                decode_digit(*byte)
                    .ok_or_else(|| format!("base64_invalid: unexpected byte {byte}"))?
            };
        }
        out.push((values[0] << 2) | (values[1] >> 4));
        if pad < 2 {
            out.push((values[1] << 4) | (values[2] >> 2));
        }
        if pad < 1 {
            out.push((values[2] << 6) | values[3]);
        }
    }
    Ok(out)
}

fn decode_digit(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}
