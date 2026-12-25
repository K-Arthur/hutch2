//! Text and native image content blocks shared across provider adapters.

use crate::json::Json;
use crate::provider::image::ImageBlock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContentBlock {
    Text(String),
    Image(ImageBlock),
}

impl ContentBlock {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text(text.into())
    }

    pub fn image(image: ImageBlock) -> Self {
        Self::Image(image)
    }

    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Image(_) => None,
        }
    }

    pub fn as_image(&self) -> Option<&ImageBlock> {
        match self {
            Self::Image(image) => Some(image),
            Self::Text(_) => None,
        }
    }

    pub fn openai_part(&self) -> Json {
        match self {
            Self::Text(text) => Json::object(vec![
                ("type", Json::string("text")),
                ("text", Json::string(text)),
            ]),
            Self::Image(image) => image.openai_part(),
        }
    }

    pub fn anthropic_part(&self) -> Json {
        match self {
            Self::Text(text) => Json::object(vec![
                ("type", Json::string("text")),
                ("text", Json::string(text)),
            ]),
            Self::Image(image) => image.anthropic_part(),
        }
    }

    pub fn responses_part(&self) -> Json {
        match self {
            Self::Text(text) => Json::object(vec![
                ("type", Json::string("input_text")),
                ("text", Json::string(text)),
            ]),
            Self::Image(image) => image.responses_part(),
        }
    }

    /// Text-only representation for collapsed history; never contains bytes.
    pub fn marker(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Image(image) => image.marker(),
        }
    }
}

pub fn text_block(text: impl Into<String>) -> ContentBlock {
    ContentBlock::text(text)
}
