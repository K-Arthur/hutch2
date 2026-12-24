//! Hutch Voice host: local-first, daemon-supervised audio/speech engine.
//!
//! Upstream engines are wrapped behind the Hutch-native traits in [`engine`];
//! everything above that boundary (protocol, session lifecycle, chunking,
//! epochs, barge-in, bounded buffers) is first-party code.

pub mod aec;
pub mod audio;
pub mod chunker;
pub mod engine;
pub mod host;
pub mod models;
pub mod protocol;
pub mod resampler;
pub mod ring;
pub mod synthetic;
pub mod vad;

pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");
