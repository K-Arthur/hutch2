use crate::json::Json;

use super::CondenseInput;
use super::input::message_text;

pub const CONDENSER_SYSTEM: &str = "You condense older middle turns of an agent conversation into one durable summary block. Preserve the goal, progress so far, remaining work, open approvals and their state, and for coding runs the critical files and failing tests. Do not invent facts. Reply in plain text using exactly these labels: Goal:, Progress:, Remaining work:, Open approvals:, Critical files:, Failing tests:";

const MAX_CONDENSE_INPUT_BYTES: usize = 32 * 1024;

pub fn build_condense_prompt(input: &CondenseInput) -> String {
    let mut out = String::new();
    out.push_str("Summarize the older middle history below.\n\nGOAL:\n");
    out.push_str(if input.goal.trim().is_empty() {
        "(not recorded)"
    } else {
        input.goal.trim()
    });
    out.push_str("\n\nAPPROVAL RECORDS:\n");
    if input.approvals.is_empty() {
        out.push_str("(none)\n");
    } else {
        for approval in &input.approvals {
            out.push_str(approval.trim());
            out.push('\n');
        }
    }
    out.push_str("\nMIDDLE HISTORY:\n");
    push_messages(&mut out, &input.source_messages);
    if out.len() > MAX_CONDENSE_INPUT_BYTES {
        let mut cut = MAX_CONDENSE_INPUT_BYTES;
        while cut > 0 && !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
        out.push_str("\n[condenser input truncated to fit]\n");
    }
    out
}

fn push_messages(out: &mut String, messages: &[Json]) {
    for message in messages {
        let role = message
            .get("role")
            .and_then(Json::as_str)
            .unwrap_or("message");
        out.push_str(&format!("[{}]\n{}\n\n", role, message_text(message)));
        if out.len() > MAX_CONDENSE_INPUT_BYTES {
            break;
        }
    }
}
