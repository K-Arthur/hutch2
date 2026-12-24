#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionGlyph {
    pub unicode: char,
    pub ascii: &'static str,
    pub word: &'static str,
}

pub const ACTION_TABLE: [ActionGlyph; 14] = [
    ActionGlyph {
        unicode: '\u{2261}',
        ascii: "[r]",
        word: "read",
    },
    ActionGlyph {
        unicode: '\u{270e}',
        ascii: "[w]",
        word: "write",
    },
    ActionGlyph {
        unicode: '\u{00b1}',
        ascii: "[e]",
        word: "edit",
    },
    ActionGlyph {
        unicode: '\u{232b}',
        ascii: "[x]",
        word: "delete",
    },
    ActionGlyph {
        unicode: '\u{2192}',
        ascii: "[m]",
        word: "move",
    },
    ActionGlyph {
        unicode: '\u{2315}',
        ascii: "[s]",
        word: "search",
    },
    ActionGlyph {
        unicode: '\u{21e9}',
        ascii: "[f]",
        word: "fetch",
    },
    ActionGlyph {
        unicode: '\u{2191}',
        ascii: "[n]",
        word: "send",
    },
    ActionGlyph {
        unicode: '\u{276f}',
        ascii: "[>]",
        word: "shell",
    },
    ActionGlyph {
        unicode: '\u{2630}',
        ascii: "[p]",
        word: "plan",
    },
    ActionGlyph {
        unicode: '\u{2726}',
        ascii: "[y]",
        word: "memory",
    },
    ActionGlyph {
        unicode: '$',
        ascii: "[$]",
        word: "cost",
    },
    ActionGlyph {
        unicode: '\u{21bb}',
        ascii: "[u]",
        word: "routine",
    },
    ActionGlyph {
        unicode: '\u{229e}',
        ascii: "[g]",
        word: "group",
    },
];

pub fn action_for(tool_name: &str) -> ActionGlyph {
    let name = tool_name.to_ascii_lowercase();
    let pick = |index: usize| ACTION_TABLE[index];
    if name.contains("memory") {
        return if name.contains("write") || name.contains("save") || name.contains("remember") {
            pick(10)
        } else {
            pick(0)
        };
    }
    if name.contains("delete") || name.contains("remove") {
        return pick(3);
    }
    if name.contains("write") && !name.contains("read") {
        return pick(1);
    }
    if name.contains("patch") || name.contains("edit") || name.contains("diff") {
        return pick(2);
    }
    if name.contains("read") || name.contains("open") || name.contains("cat") {
        return pick(0);
    }
    if name.contains("move") || name.contains("rename") {
        return pick(4);
    }
    if name.contains("search") || name.contains("find") || name.contains("grep") {
        return pick(5);
    }
    if name.contains("fetch") || name.contains("download") || name.contains("http_get") {
        return pick(6);
    }
    if is_send(&name) {
        return pick(7);
    }
    if name.contains("plan") || name.contains("todo") || name.contains("step") {
        return pick(9);
    }
    if name.contains("routine") || name.contains("schedule") || name.contains("cron") {
        return pick(12);
    }
    if name.contains("group") || name.contains("batch") {
        return pick(13);
    }
    if name.contains("cost") || name.contains("spend") || name.contains("budget") {
        return pick(11);
    }
    if is_shell(&name) {
        return pick(8);
    }
    ActionGlyph {
        unicode: '\u{00b7}',
        ascii: "[?]",
        word: "other",
    }
}

fn is_send(name: &str) -> bool {
    name.contains("send")
        || name.contains("message")
        || name.contains("mail")
        || name.contains("email")
}

fn is_shell(name: &str) -> bool {
    name.contains("shell")
        || name.contains("command")
        || name.contains("bash")
        || name.contains("exec")
        || name.contains("terminal")
}

pub fn daemon_glyph(state: &str, unicode: bool) -> char {
    match (state, unicode) {
        ("running", true) => '\u{25cf}',
        ("starting", true) => '\u{25d0}',
        ("stopped", true) => '\u{25cb}',
        ("crashed", true) | ("unreachable", true) => '\u{2715}',
        ("stopping", true) | ("cancelling", true) | ("waiting_approval", true) => '\u{25d0}',
        ("completed", true) => '\u{2713}',
        ("failed", true) | ("interrupted", true) => '\u{2715}',
        ("parked", true) => '\u{29d7}',
        ("running", false) => '*',
        ("starting", false) => '~',
        ("stopped", false) => '.',
        ("crashed", false) | ("unreachable", false) => 'x',
        ("cancelling", false) | ("waiting_approval", false) | ("stopping", false) => '~',
        ("completed", false) => '+',
        ("failed", false) | ("interrupted", false) => 'x',
        ("parked", false) => '!',
        _ => {
            if unicode {
                '\u{25cb}'
            } else {
                '.'
            }
        }
    }
}

/// The heavy rail down the left of your own message. Bold and Primary where it
/// is drawn, so it reads without colour as the thicker line.
pub fn user_rail(unicode: bool) -> char {
    if unicode { '\u{2503}' } else { '|' }
}

/// The thin rail down the left of the bot's work (tool calls and reply).
pub fn bot_rail(unicode: bool) -> char {
    if unicode { '\u{2502}' } else { ':' }
}

/// The prompt that starts your message, after the rail.
pub fn prompt(unicode: bool) -> char {
    if unicode { '\u{203a}' } else { '>' }
}

pub fn run_glyph(state: &str, unicode: bool) -> char {
    let mapped = match state {
        "completed" => "completed",
        "failed" => "failed",
        "interrupted" => "interrupted",
        "cancelled" => "stopped",
        "waiting_approval" => "waiting_approval",
        "cancelling" => "cancelling",
        "starting" => "starting",
        "running" => "running",
        "queued" => "stopped",
        other => other,
    };
    daemon_glyph(mapped, unicode)
}

pub fn run_word(state: &str) -> &'static str {
    match state {
        "queued" => "queued",
        "starting" => "starting",
        "running" => "working",
        "waiting_approval" => "waiting on you",
        "cancelling" => "cancelling",
        "completed" => "completed",
        "failed" => "failed",
        "cancelled" => "cancelled",
        "interrupted" => "interrupted",
        _ => "idle",
    }
}

pub fn tool_glyph(status: &str, unicode: bool) -> char {
    match status {
        "parked" => daemon_glyph("parked", unicode),
        "done" => daemon_glyph("completed", unicode),
        "failed" | "denied" => daemon_glyph("failed", unicode),
        _ => daemon_glyph("running", unicode),
    }
}

pub fn tool_word(status: &str) -> &'static str {
    match status {
        "parked" => "parked waiting on you",
        "done" => "done",
        "failed" => "failed",
        "denied" => "denied by policy",
        "proposed" => "proposed",
        _ => "running",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_mapping_covers_the_documented_classes() {
        assert_eq!(action_for("file.read").word, "read");
        assert_eq!(action_for("file.write").word, "write");
        assert_eq!(action_for("file.delete").word, "delete");
        assert_eq!(action_for("net.send").word, "send");
        assert_eq!(action_for("shell").word, "shell");
        assert_eq!(action_for("memory.write").word, "memory");
        assert_eq!(action_for("memory.read").word, "read");
        assert_eq!(action_for("unknown.tool").ascii, "[?]");
    }

    #[test]
    fn glyphs_have_ascii_fallbacks() {
        assert_eq!(daemon_glyph("running", true), '\u{25cf}');
        assert_eq!(daemon_glyph("running", false), '*');
        assert_eq!(run_word("cancelled"), "cancelled");
        assert_eq!(run_word("completed"), "completed");
        assert_eq!(tool_word("parked"), "parked waiting on you");
    }
}
