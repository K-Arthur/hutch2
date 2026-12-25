//! `hutch-media` engine library: pinned FFmpeg inspection, non-destructive
//! project validation, OTIO mapping, caption generation and render planning.

pub mod analyze;
pub mod captions;
pub mod compile;
pub mod encode;
pub mod engine_cache;
pub mod error;
pub mod nle;
pub mod normalize;
pub mod otio;
pub mod pin;
pub mod probe;
mod probe_timing;
pub mod proc;
pub mod project;
pub mod protocol;
pub mod qc;
pub mod render;
pub mod script_match;
pub mod style_measure;
pub mod sync;
pub mod thumbnail;
pub mod verify;

pub use error::{EngineError, EngineResult};
