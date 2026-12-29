//! Multimodal image block validation and wire formatting guardrails.
//!
//! Images from tools/MCP results are decoded once, checked against an allowlist
//! (PNG/JPEG/WebP), dimension/byte/count caps, and stripped of JPEG EXIF before
//! they can reach a model request. Base64 is never dumped into text content.

mod codec;

use crate::json::Json;
use codec::{decode_base64_checked, image_dimensions, strip_jpeg_exif};

pub const ALLOWED_IMAGE_MIMES: &[&str] = &["image/png", "image/jpeg", "image/webp"];
pub const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_IMAGE_SIDE: u32 = 8192;
pub const MAX_IMAGES_PER_TURN: usize = 4;
pub const MAX_TOTAL_IMAGE_BYTES: usize = 16 * 1024 * 1024;

/// One validated image content block. Raw bytes are not kept in transcripts;
/// `artifact_id` is the stable content address (`sha256:<hex>`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageBlock {
    pub mime: String,
    pub data_base64: String,
    pub width: u32,
    pub height: u32,
    pub alt: Option<String>,
    pub artifact_id: String,
}

impl ImageBlock {
    /// Decode, validate, strip metadata, and hash one image. Never panics on
    /// malformed input; all failures are explicit `image_*` errors.
    pub fn from_base64(mime: &str, data: &str, alt: Option<&str>) -> Result<Self, String> {
        let normalized = normalize_mime(mime)?;
        let payload = strip_data_uri(data, &normalized)?;
        let decoded = decode_base64_checked(payload)?;
        let (width, height) = image_dimensions(&decoded, &normalized)?;
        let clean = if normalized == "image/jpeg" {
            strip_jpeg_exif(decoded)
        } else {
            decoded
        };
        let block = Self {
            mime: normalized,
            artifact_id: format!("sha256:{}", crate::sha256::sha256_hex(&clean)),
            data_base64: codec::encode_base64(&clean),
            width,
            height,
            alt: alt.map(str::to_string),
        };
        block.validate()?;
        Ok(block)
    }

    /// Re-check a block constructed directly (for example from persisted
    /// artifacts) against the allowlist and caps.
    pub fn validate(&self) -> Result<(), String> {
        let mime = normalize_mime(&self.mime)?;
        if self.mime != mime {
            return Err(format!(
                "image_invalid: MIME {} must be normalized as {mime}",
                self.mime
            ));
        }
        if self.width == 0
            || self.height == 0
            || self.width > MAX_IMAGE_SIDE
            || self.height > MAX_IMAGE_SIDE
        {
            return Err(format!(
                "image_too_large: {}x{} exceeds {}px side limit",
                self.width, self.height, MAX_IMAGE_SIDE
            ));
        }
        if (self.data_base64.len() / 4 + 1) * 3 > MAX_IMAGE_BYTES + 3 {
            return Err("image_too_large: encoded image exceeds size limit".to_string());
        }
        let decoded = decode_base64_checked(&self.data_base64)?;
        if decoded.len() > MAX_IMAGE_BYTES {
            return Err(format!(
                "image_too_large: {} bytes exceeds {} byte image limit",
                decoded.len(),
                MAX_IMAGE_BYTES
            ));
        }
        let (width, height) = image_dimensions(&decoded, &mime)?;
        if width != self.width || height != self.height {
            return Err(format!(
                "image_invalid: declared {}x{} does not match encoded {width}x{height}",
                self.width, self.height
            ));
        }
        Ok(())
    }

    pub fn decoded_len(&self) -> Result<usize, String> {
        decode_base64_checked(&self.data_base64).map(|bytes| bytes.len())
    }

    /// `data:<mime>;base64,...`, used by OpenAI-compatible `image_url` parts.
    pub fn data_uri(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.data_base64)
    }

    /// OpenAI chat-completions content part.
    pub fn openai_part(&self) -> Json {
        Json::object(vec![
            ("type", Json::string("image_url")),
            (
                "image_url",
                Json::object(vec![("url", Json::string(self.data_uri()))]),
            ),
        ])
    }

    /// Anthropic Messages image block.
    pub fn anthropic_part(&self) -> Json {
        Json::object(vec![
            ("type", Json::string("image")),
            (
                "source",
                Json::object(vec![
                    ("type", Json::string("base64")),
                    ("media_type", Json::string(&self.mime)),
                    ("data", Json::string(&self.data_base64)),
                ]),
            ),
        ])
    }

    /// OpenAI Responses `input_image` content item.
    pub fn responses_part(&self) -> Json {
        Json::object(vec![
            ("type", Json::string("input_image")),
            ("image_url", Json::string(self.data_uri())),
        ])
    }

    /// Compact text marker for older collapsed history. Keeps the artifact id
    /// so a later turn can re-open the image on demand without sending bytes.
    pub fn marker(&self) -> String {
        format!(
            "[image artifact_id={} mime={} {}x{}]",
            self.artifact_id, self.mime, self.width, self.height
        )
    }
}

/// Validate a batch: allowlist, per-image and aggregate caps, and dedupe by
/// artifact hash. Order is preserved.
pub fn validate_image_batch(images: &[ImageBlock]) -> Result<Vec<ImageBlock>, String> {
    let mut out: Vec<ImageBlock> = Vec::new();
    let mut total = 0usize;
    for image in images {
        image.validate()?;
        if out.iter().any(|seen| seen.artifact_id == image.artifact_id) {
            continue;
        }
        let size = image.decoded_len()?;
        total = total.saturating_add(size);
        if total > MAX_TOTAL_IMAGE_BYTES {
            return Err(format!(
                "image_too_large: total images exceed {} bytes",
                MAX_TOTAL_IMAGE_BYTES
            ));
        }
        if out.len() >= MAX_IMAGES_PER_TURN {
            return Err(format!(
                "image_too_large: more than {MAX_IMAGES_PER_TURN} images in one turn"
            ));
        }
        out.push(image.clone());
    }
    Ok(out)
}

/// Standard base64 encoding for local artifact bytes before validation.
pub fn encode_base64(bytes: &[u8]) -> String {
    codec::encode_base64(bytes)
}

/// Decode a base64 provider payload with the same bounds as image validation.
pub fn decode_base64(data: &str) -> Result<Vec<u8>, String> {
    codec::decode_base64_checked(data)
}

/// Inspect and clean one provider image payload (strips JPEG EXIF, rejects
/// unsupported MIME, zero/oversized dimensions and byte overflows).
pub fn inspect_image_bytes(
    mime: &str,
    bytes: &[u8],
) -> Result<(String, Vec<u8>, u32, u32), String> {
    let block = ImageBlock::from_base64(mime, &encode_base64(bytes), None)?;
    let clean = codec::decode_base64_checked(&block.data_base64)?;
    Ok((block.mime, clean, block.width, block.height))
}

fn normalize_mime(mime: &str) -> Result<String, String> {
    let normalized = mime.trim().to_ascii_lowercase();
    if ALLOWED_IMAGE_MIMES.contains(&normalized.as_str()) {
        Ok(normalized)
    } else {
        Err(format!(
            "image_unsupported: MIME {mime:?} is not one of {}",
            ALLOWED_IMAGE_MIMES.join(", ")
        ))
    }
}

fn strip_data_uri<'a>(data: &'a str, expected_mime: &str) -> Result<&'a str, String> {
    let trimmed = data.trim();
    let Some((header, payload)) = trimmed.split_once(',') else {
        return Ok(trimmed);
    };
    if !header.starts_with("data:") || !header.ends_with(";base64") {
        return Err("image_invalid: data URI must be base64 encoded".to_string());
    }
    let declared = header
        .trim_start_matches("data:")
        .trim_end_matches(";base64")
        .to_ascii_lowercase();
    if declared != expected_mime {
        return Err(format!(
            "image_invalid: data URI MIME {declared} does not match {expected_mime}"
        ));
    }
    Ok(payload)
}

#[cfg(test)]
#[path = "image_tests.rs"]
mod tests;
