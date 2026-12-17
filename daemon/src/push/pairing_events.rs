//! C3 `pairing` event writers for the QR pairing routes (C3 1.3.0).
//!
//! Each event carries only session and device metadata, never a token, key or
//! pairing code. Events are store-scoped so they do not invent a run id.

use crate::json::Json;
use crate::store::{EventType, RecordDraft, Source, Store, StoreError};
use crate::time::now_rfc3339;

pub fn record_session_created(
    store: &Store,
    session_id: &str,
    expires_at: &str,
) -> Result<(), StoreError> {
    append_pairing(
        store,
        Json::object(vec![
            ("event", Json::string("session_created")),
            ("session_id", Json::string(session_id)),
            ("expires_at", Json::string(expires_at)),
        ]),
    )
}

pub fn record_paired(
    store: &Store,
    device_id: &str,
    platform: &str,
    device_name: &str,
    paired_at: &str,
) -> Result<(), StoreError> {
    append_pairing(
        store,
        Json::object(vec![
            ("event", Json::string("paired")),
            ("device_id", Json::string(device_id)),
            ("platform", Json::string(platform)),
            ("device_name", Json::string(device_name)),
            ("paired_at", Json::string(paired_at)),
        ]),
    )
}

pub fn record_device_removed(store: &Store, device_id: &str) -> Result<(), StoreError> {
    append_pairing(
        store,
        Json::object(vec![
            ("event", Json::string("device_removed")),
            ("device_id", Json::string(device_id)),
        ]),
    )
}

fn append_pairing(store: &Store, payload: Json) -> Result<(), StoreError> {
    let draft = RecordDraft::store_scoped(
        EventType::Pairing,
        now_rfc3339(),
        Source::hutch("hutch:push"),
        payload,
    );
    store.append(draft).map(|_| ())
}
