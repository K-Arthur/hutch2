use crate::keys::KeyEntry;

const fn entry(key: &'static str, action: &'static str) -> KeyEntry {
    KeyEntry { key, action }
}

pub const BOT_SETTINGS: &[KeyEntry] = &[
    entry("j / k or arrows", "move between settings"),
    entry("enter", "edit field, model or cap"),
    entry("f", "cycle resident face"),
    entry("space", "toggle zero data retention"),
    entry("d", "duplicate this bot"),
    entry("esc", "cancel edit; else back"),
];

pub const FIRST_RUN: &[KeyEntry] = &[
    entry("s / enter", "start daemon when stopped"),
    entry("a", "paste a provider key"),
    entry("b", "paste an OpenCode Go or Command Code plan key"),
    entry("c", "probe a local Ollama/LM Studio model"),
    entry("w", "choose workspace folder"),
    entry("enter", "save assistant name"),
    entry("esc", "back"),
];

pub const HELP_LEFT_GRID: [(&str, &str); 9] = [
    ("ctrl+k", "command palette"),
    ("ctrl+p", "switch chat or bot"),
    ("ctrl+n", "new chat"),
    ("ctrl+shift+p", "new private chat"),
    ("ctrl+.", "spend overlay"),
    ("ctrl+b", "toggle sidebar"),
    ("ctrl+g", "go to a section"),
    ("ctrl+m", "model selection"),
    ("esc", "back out · stop run"),
];

pub const HELP_RIGHT_GRID: [(&str, &str); 9] = [
    ("enter", "send"),
    ("shift+enter", "new line"),
    ("/", "actions list"),
    ("@", "address a bot"),
    ("j / k", "move between blocks"),
    ("r", "receipts for the run"),
    ("d", "diff (coding runs)"),
    ("ctrl+shift+t", "cycle theme"),
    ("ctrl+shift+a", "permission posture"),
];
