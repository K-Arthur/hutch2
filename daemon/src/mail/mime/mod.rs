//! Bounded RFC 5322/MIME parsing and composition for IMAP, SMTP and the
//! Gmail raw send payload. Inbound mail is untrusted: every field is decoded
//! with fixed limits and never interpreted as instructions.

mod build;
mod decode;
mod parse;

pub use build::build_outgoing;
pub use decode::html_to_text;
pub use parse::{
    ParsedMessage, header_map, parse_headers, parse_message, parse_message_ids, split_addresses,
};

pub const MAX_MESSAGE_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_BODY_TEXT_BYTES: usize = 128 * 1024;

#[cfg(test)]
mod tests;
