//! Multimodal content blocks shared by tool/MCP results, provider request
//! builders, and history processing. Images become native provider blocks;
//! base64 bytes never get flattened into text tokens.

use crate::json::Json;

use super::image::ImageBlock;
pub use super::image::validate_image_batch;

mod artifacts;
mod parts;
pub use artifacts::{cap_message_content, image_markers, result_artifact_blocks};
pub use parts::{message_images, responses_content_items};

mod content;
pub use content::{ContentBlock, text_block};

/// One tool result with text and optional native image blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolResultMessage {
    pub tool_call_id: String,
    pub name: Option<String>,
    pub blocks: Vec<ContentBlock>,
    pub is_error: bool,
}

impl ToolResultMessage {
    pub fn new(
        tool_call_id: impl Into<String>,
        name: Option<&str>,
        blocks: Vec<ContentBlock>,
    ) -> Self {
        Self {
            tool_call_id: tool_call_id.into(),
            name: name.map(str::to_string),
            blocks,
            is_error: false,
        }
    }

    pub fn images(&self) -> Vec<&ImageBlock> {
        self.blocks
            .iter()
            .filter_map(ContentBlock::as_image)
            .collect()
    }

    pub fn has_images(&self) -> bool {
        self.blocks.iter().any(|block| block.as_image().is_some())
    }

    pub fn text(&self) -> String {
        self.blocks
            .iter()
            .filter_map(ContentBlock::as_text)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// OpenAI-compatible tool message. Text-only results keep string content;
    /// image-bearing results become a content-part array.
    pub fn openai_message(&self) -> Json {
        let mut entries = vec![
            ("role".to_string(), Json::string("tool")),
            ("tool_call_id".to_string(), Json::string(&self.tool_call_id)),
        ];
        if let Some(name) = &self.name {
            entries.push(("name".to_string(), Json::string(name)));
        }
        entries.push(("content".to_string(), parts_or_string(&self.blocks, false)));
        Json::Object(entries)
    }

    /// Anthropic `tool_result` block (caller wraps it in a user message).
    pub fn anthropic_block(&self) -> Json {
        let mut entries = vec![
            ("type".to_string(), Json::string("tool_result")),
            ("tool_use_id".to_string(), Json::string(&self.tool_call_id)),
            ("content".to_string(), parts_or_string(&self.blocks, true)),
        ];
        if self.is_error {
            entries.push(("is_error".to_string(), Json::from(true)));
        }
        Json::Object(entries)
    }

    /// Responses `function_call_output.output`: string when text-only, content
    /// item array when images are attached.
    pub fn responses_output(&self) -> Json {
        let has_images = self.has_images();
        if !has_images {
            return Json::string(self.text());
        }
        let parts = self
            .blocks
            .iter()
            .map(ContentBlock::responses_part)
            .collect();
        Json::Array(parts)
    }
}

fn parts_or_string(blocks: &[ContentBlock], anthropic: bool) -> Json {
    let has_images = blocks
        .iter()
        .any(|block| matches!(block, ContentBlock::Image(_)));
    if !has_images {
        let text = blocks
            .iter()
            .filter_map(ContentBlock::as_text)
            .collect::<Vec<_>>()
            .join("\n");
        return Json::string(text);
    }
    let parts = blocks
        .iter()
        .map(|block| {
            if anthropic {
                block.anthropic_part()
            } else {
                block.openai_part()
            }
        })
        .collect();
    Json::Array(parts)
}

/// Validate the image blocks attached to a request/tool result batch.
pub fn validate_blocks(blocks: &[ContentBlock]) -> Result<Vec<ContentBlock>, String> {
    let images: Vec<ImageBlock> = blocks
        .iter()
        .filter_map(|block| block.as_image().cloned())
        .collect();
    let validated = validate_image_batch(&images)?;
    let mut remaining = validated.into_iter();
    let mut out = Vec::with_capacity(blocks.len());
    for block in blocks {
        match block {
            ContentBlock::Text(text) => out.push(ContentBlock::Text(text.clone())),
            ContentBlock::Image(_) => {
                let Some(image) = remaining.next() else {
                    continue;
                };
                let duplicate = out.iter().any(|seen| {
                    seen.as_image()
                        .is_some_and(|img| img.artifact_id == image.artifact_id)
                });
                if !duplicate {
                    out.push(ContentBlock::Image(image));
                }
            }
        }
    }
    Ok(out)
}

/// Build OpenAI-compatible user content: plain string when text-only so
/// existing prompt prefixes stay byte-identical; content array with native
/// image parts when images are attached.
pub fn openai_user_content(text: &str, attachments: &[ContentBlock]) -> Json {
    if !attachments
        .iter()
        .any(|block| matches!(block, ContentBlock::Image(_)))
    {
        let mut combined = String::from(text);
        for block in attachments {
            if let ContentBlock::Text(extra) = block
                && !extra.is_empty()
            {
                if !combined.is_empty() {
                    combined.push_str("\n\n");
                }
                combined.push_str(extra);
            }
        }
        return Json::string(combined);
    }
    let mut parts = Vec::new();
    if !text.is_empty() {
        parts.push(ContentBlock::text(text).openai_part());
    }
    for block in attachments {
        parts.push(block.openai_part());
    }
    Json::Array(parts)
}

/// Build Anthropic user content: string when text-only, block array with
/// native image blocks when images are attached.
pub fn anthropic_user_content(text: &str, attachments: &[ContentBlock]) -> Json {
    if !attachments
        .iter()
        .any(|block| matches!(block, ContentBlock::Image(_)))
    {
        let mut combined = String::from(text);
        for block in attachments {
            if let ContentBlock::Text(extra) = block
                && !extra.is_empty()
            {
                if !combined.is_empty() {
                    combined.push_str("\n\n");
                }
                combined.push_str(extra);
            }
        }
        return Json::string(combined);
    }
    let mut parts = Vec::new();
    if !text.is_empty() {
        parts.push(ContentBlock::text(text).anthropic_part());
    }
    for block in attachments {
        parts.push(block.anthropic_part());
    }
    Json::Array(parts)
}

/// Validate every image attached to a request or carried in tool results
/// before provider spend. Applies per-image, per-turn and aggregate caps.
pub fn validate_request_blocks(request: &super::routing::RunRequest) -> Result<(), String> {
    let mut images = Vec::new();
    for block in &request.attachments {
        if let Some(image) = block.as_image() {
            images.push(image.clone());
        }
    }
    for result in &request.tool_results {
        for block in &result.blocks {
            if let Some(image) = block.as_image() {
                images.push(image.clone());
            }
        }
    }
    validate_image_batch(&images)?;
    Ok(())
}
