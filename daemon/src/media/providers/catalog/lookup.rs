//! Canonical lookup over the media provider registry.

use super::{ENTRIES, MediaProvider};

/// Canonical order of every registered media provider id.
pub fn all() -> &'static [MediaProvider] {
    ENTRIES
}

/// Look up a provider by canonical id or documented alias (ASCII case-insensitive).
pub fn resolve_alias(value: &str) -> Option<&'static str> {
    let needle = value.trim();
    if needle.is_empty() {
        return None;
    }
    ENTRIES
        .iter()
        .find(|entry| {
            entry.id.eq_ignore_ascii_case(needle)
                || entry
                    .aliases
                    .iter()
                    .any(|alias| alias.eq_ignore_ascii_case(needle))
        })
        .map(|entry| entry.id)
}

pub fn find(id: &str) -> Option<&'static MediaProvider> {
    resolve_alias(id).and_then(|canonical| ENTRIES.iter().find(|entry| entry.id == canonical))
}
