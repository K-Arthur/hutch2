pub const REFUSAL_UNPAIRED: &str =
    "This channel is paired to a different account. The message was refused and not acted on.";
pub const REFUSAL_APPROVAL: &str = "Approvals are decided with the buttons in your paired private chat, or on the Hutch desktop or phone approval surface. Typed replies in this channel cannot approve. Nothing was approved.";
pub const REFUSAL_WAITING: &str = "This job is waiting for a decision. Use the approval buttons in your paired private chat, or the Hutch desktop or phone approval surface. Typed replies cannot decide it.";
pub const REFUSAL_CHAT: &str = "This Telegram chat is not the authorized private chat for this Hutch channel. Nothing was acted on.";

pub fn telegram_paired(paired_user_id: &str, sender: &str) -> bool {
    let left = paired_user_id.trim();
    let right = sender.trim();
    !left.is_empty() && left == right
}

pub fn email_paired(paired_address: &str, sender: &str) -> bool {
    let left = paired_address.trim().to_ascii_lowercase();
    let right = sender.trim().to_ascii_lowercase();
    !left.is_empty() && left == right
}

pub fn subject_allowed(marker: Option<&str>, subject: &str) -> bool {
    let Some(marker) = marker.map(str::trim).filter(|value| !value.is_empty()) else {
        return true;
    };
    subject.trim_start().starts_with(marker)
}

pub fn is_approval_reply(text: &str) -> bool {
    let normalized = normalize(text);
    let words: Vec<&str> = normalized.split_whitespace().collect();
    if words.is_empty() {
        return false;
    }
    let exact = [
        "yes",
        "y",
        "yeah",
        "yep",
        "approve",
        "approved",
        "approve once",
        "approve class",
        "approve always",
        "allow",
        "allow once",
        "allow always",
        "ok",
        "okay",
        "sure",
        "go ahead",
        "do it",
        "proceed",
        "no",
        "n",
        "deny",
        "denied",
        "reject",
        "reject once",
        "cancel",
        "stop",
    ];
    if exact.contains(&normalized.as_str()) {
        return true;
    }
    matches!(
        words[0],
        "yes" | "approve" | "allow" | "deny" | "reject" | "no"
    )
}

fn normalize(text: &str) -> String {
    let lower = text.trim().to_ascii_lowercase();
    let cleaned: String = lower
        .chars()
        .map(|character| {
            if character.is_alphanumeric() {
                character
            } else {
                ' '
            }
        })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}
