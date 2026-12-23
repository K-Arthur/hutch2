use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::channel::DaemonClient;
use crate::models::ChatSummary;

const LIST_CACHE_TTL: Duration = Duration::from_secs(2);

struct CachedChats {
    at: Instant,
    generation: u64,
    value: Vec<ChatSummary>,
}

static CHAT_CACHE: LazyLock<Mutex<HashMap<String, CachedChats>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Drops the derived chat list cache after a local write, so a new chat or
/// linked run shows up on the next read instead of waiting out the TTL.
pub fn invalidate() {
    if let Ok(mut cache) = CHAT_CACHE.lock() {
        cache.clear();
    }
}

/// Shares one chat list computation for up to the read cache TTL between the
/// boot read and route reads. Daemon writes bump the client generation and
/// local chat writes clear the cache immediately.
pub fn cached(
    client: Option<&DaemonClient>,
    app_data: &Path,
    build: impl FnOnce() -> Vec<ChatSummary>,
) -> Vec<ChatSummary> {
    let generation = client.map(DaemonClient::cache_generation).unwrap_or(0);
    let base = client.map(DaemonClient::base_url).unwrap_or("");
    let key = format!("{}|{base}", app_data.display());
    let now = Instant::now();
    if let Ok(cache) = CHAT_CACHE.lock()
        && let Some(entry) = cache.get(&key)
        && entry.generation == generation
        && now.duration_since(entry.at) < LIST_CACHE_TTL
    {
        return entry.value.clone();
    }
    let value = build();
    store(key, generation, now, value)
}

fn store(key: String, generation: u64, now: Instant, value: Vec<ChatSummary>) -> Vec<ChatSummary> {
    if let Ok(mut cache) = CHAT_CACHE.lock() {
        cache.retain(|_, entry| {
            entry.generation == generation && now.duration_since(entry.at) < LIST_CACHE_TTL
        });
        if cache.len() >= 16 {
            cache.clear();
        }
        cache.insert(
            key,
            CachedChats {
                at: now,
                generation,
                value: value.clone(),
            },
        );
    }
    value
}
