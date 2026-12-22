//! First-party Web Push (RFC 8291 aes128gcm) and content-free payload helpers
//! shared by the daemon, the relay tests and the mobile bridge.
//!
//! The payload inside the encryption is the S3.6 shape only: counts, times and
//! HMAC-keyed ids. No titles, previews, names or raw ids enter the plaintext.

pub mod content;
pub mod web_push;

pub use content::{
    ContentFreePayload, Counts, FIXED_BODY_SIZES, Ids, Times, collapse_topic, decode_payload,
    encode_payload, keyed_id, matches_keyed_id, pad_to_fixed_size, unpad_fixed_size,
};
pub use web_push::{
    HEADER_LEN, RECORD_SIZE, decrypt, encrypt, encrypt_with, generate_device_keypair,
    validate_device_public_key,
};
