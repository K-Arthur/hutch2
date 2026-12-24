use std::collections::HashMap;
use std::sync::Mutex;

use crate::json::Json;
use crate::provider::capability::{ResponsesApi, STATE_CHAINING_PREVIOUS_RESPONSE_ID};

#[derive(Clone, Debug)]
struct ChainState {
    response_id: Option<String>,
    message_count: usize,
    prefix_hash: String,
    model: String,
}

#[derive(Clone, Debug)]
pub struct ChainChoice {
    pub previous_response_id: Option<String>,
    pub prefix_len: Option<usize>,
    pub store: bool,
}

#[derive(Default)]
pub struct ChainStore {
    states: Mutex<HashMap<String, ChainState>>,
}

impl ChainStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn choose(
        &self,
        run_id: &str,
        model: &str,
        messages: &[Json],
        api: &ResponsesApi,
        allow_store: bool,
    ) -> ChainChoice {
        if !allow_store
            || !api.store_allowed
            || api.state_chaining.as_deref() != Some(STATE_CHAINING_PREVIOUS_RESPONSE_ID)
        {
            return ChainChoice {
                previous_response_id: None,
                prefix_len: None,
                store: false,
            };
        }
        let mut states = lock(&self.states);
        let chained = states.get(run_id).and_then(|state| {
            let response_id = state.response_id.as_ref()?;
            if state.model != model
                || state.message_count == 0
                || state.message_count > messages.len()
            {
                return None;
            }
            let prefix = hash_messages(&messages[..state.message_count]);
            (prefix == state.prefix_hash).then(|| ChainChoice {
                previous_response_id: Some(response_id.clone()),
                prefix_len: Some(state.message_count),
                store: true,
            })
        });
        if let Some(choice) = chained {
            return choice;
        }
        states.remove(run_id);
        ChainChoice {
            previous_response_id: None,
            prefix_len: None,
            store: true,
        }
    }

    pub fn complete(
        &self,
        run_id: &str,
        model: &str,
        messages: &[Json],
        response_id: Option<&str>,
        store: bool,
    ) {
        let mut states = lock(&self.states);
        if !store {
            states.remove(run_id);
            return;
        }
        states.insert(
            run_id.to_string(),
            ChainState {
                response_id: response_id.map(str::to_string),
                message_count: messages.len(),
                prefix_hash: hash_messages(messages),
                model: model.to_string(),
            },
        );
    }

    pub fn reset(&self, run_id: &str) {
        lock(&self.states).remove(run_id);
    }

    pub fn last_response_id(&self, run_id: &str) -> Option<String> {
        lock(&self.states)
            .get(run_id)
            .and_then(|state| state.response_id.clone())
    }
}

fn hash_messages(messages: &[Json]) -> String {
    let text = Json::Array(messages.to_vec()).to_string();
    crate::sha256::sha256_hex(text.as_bytes())
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
#[path = "chain_tests.rs"]
mod tests;
