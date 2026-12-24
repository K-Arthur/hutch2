//! `hutch-media` engine library: pinned FFmpeg inspection, non-destructive
//! project validation, OTIO mapping, caption generation and render planning.

pub mod analyze;
pub mod captions;
pub mod compile;
pub mod encode;
pub mod engine_cache;
pub mod error;
pub mod otio;
pub mod pin;
pub mod probe;
pub mod proc;
pub mod project;
pub mod protocol;
pub mod render;
pub mod thumbnail;
pub mod verify;

pub use error::{EngineError, EngineResult};
