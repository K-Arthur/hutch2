use crate::json::Json;

/// One provider-visible request prefix for a run on one route: hashes of the
/// `tools` array and each `messages` entry that were actually sent. Prompt
/// caches key on this prefix, so it is compared step by step.
#[derive(Clone, Debug)]
pub(super) struct PrefixSnapshot {
    route: String,
    tools_sha256: Option<String>,
    message_sha256: Vec<String>,
}

/// A detected mid-run prefix change with the suffix a provider would have to
/// re-read (or rewrite into its cache) from the first changed point onward.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefixDelta {
    pub reasons: Vec<&'static str>,
    pub first_changed_message: Option<usize>,
    pub re_read_bytes: usize,
    pub re_read_tokens: u64,
}

/// Compares the next outbound request against the previous one for the same
/// route. A different route starts a fresh cache anyway, so no delta is
/// reported there. Returns the delta (if any) and the snapshot to store.
pub(super) fn compare(
    previous: Option<&PrefixSnapshot>,
    route: &str,
    tools: Option<&Json>,
    messages: &[Json],
    condensed: bool,
    context_limit_shrink: bool,
) -> (Option<PrefixDelta>, PrefixSnapshot) {
    let current = PrefixSnapshot {
        route: route.to_string(),
        tools_sha256: tools.map(hash_json),
        message_sha256: messages.iter().map(hash_json).collect(),
    };
    let Some(previous) = previous else {
        return (None, current);
    };
    if previous.route != route {
        return (None, current);
    }
    let tools_changed = previous.tools_sha256 != current.tools_sha256;
    let common = common_count(&previous.message_sha256, &current.message_sha256);
    let message_changed = common
        < previous
            .message_sha256
            .len()
            .min(current.message_sha256.len());
    let reasons = reasons(
        tools_changed,
        message_changed,
        condensed,
        context_limit_shrink,
    );
    if reasons.is_empty() {
        return (None, current);
    }
    let (re_read_bytes, first_changed_message) =
        re_read_scope(tools, messages, common, tools_changed, message_changed);
    let re_read_tokens = ((re_read_bytes as u64).saturating_add(3)) / 4;
    let delta = PrefixDelta {
        reasons,
        first_changed_message,
        re_read_bytes,
        re_read_tokens,
    };
    (Some(delta), current)
}

fn hash_json(value: &Json) -> String {
    crate::sha256::sha256_hex(value.to_string().as_bytes())
}

fn common_count(previous: &[String], current: &[String]) -> usize {
    previous
        .iter()
        .zip(current)
        .take_while(|(left, right)| left == right)
        .count()
}

fn reasons(
    tools_changed: bool,
    message_changed: bool,
    condensed: bool,
    context_limit_shrink: bool,
) -> Vec<&'static str> {
    let mut reasons = Vec::new();
    if tools_changed {
        reasons.push("tool_list_changed");
    }
    if message_changed {
        if condensed {
            reasons.push("context_condense");
        } else if context_limit_shrink {
            reasons.push("context_limit_shrink");
        } else {
            reasons.push("history_rewritten");
        }
    }
    reasons
}

fn re_read_scope(
    tools: Option<&Json>,
    messages: &[Json],
    common: usize,
    tools_changed: bool,
    message_changed: bool,
) -> (usize, Option<usize>) {
    if tools_changed {
        let tools_bytes = tools.map(|value| value.to_string().len()).unwrap_or(0);
        let messages_bytes = Json::Array(messages.to_vec()).to_string().len();
        let first = message_changed.then_some(common);
        return (tools_bytes + messages_bytes, first);
    }
    let start = common.min(messages.len());
    let suffix_bytes = Json::Array(messages[start..].to_vec()).to_string().len();
    (suffix_bytes, Some(common))
}
