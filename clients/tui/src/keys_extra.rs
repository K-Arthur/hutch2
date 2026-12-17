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

pub const TABS: &[KeyEntry] = &[
    entry("ctrl+tab / ctrl+shift+tab", "next / previous open chat tab"),
    entry("alt+down / alt+up", "next / previous open chat tab"),
    entry("alt+1..9", "jump to an open chat tab"),
    entry(
        "ctrl+shift+w",
        "close the current chat tab (main stays pinned)",
    ),
    entry("ctrl+alt+t", "reopen the last closed chat tab"),
];

pub const HELP_LEFT_GRID: [(&str, &str); 10] = [
    ("ctrl+k", "command palette"),
    ("ctrl+p", "switch chat or bot"),
    ("ctrl+n", "new chat"),
    ("ctrl+shift+p", "new private chat"),
    ("ctrl+.", "spend overlay"),
    ("ctrl+b", "toggle sidebar"),
    ("ctrl+g", "go to a section"),
    ("ctrl+m", "model selection"),
    ("ctrl+tab / alt+↓", "next chat tab"),
    ("esc", "back out · stop run"),
];

pub const HELP_RIGHT_GRID: [(&str, &str); 10] = [
    ("enter", "send"),
    ("shift+enter", "new line"),
    ("/", "actions list"),
    ("@", "address a bot"),
    ("j / k", "move between blocks"),
    ("r", "receipts for the run"),
    ("d", "diff (coding runs)"),
    ("ctrl+shift+t", "cycle theme"),
    ("ctrl+shift+a", "permission posture"),
    ("ctrl+shift+w", "close chat tab"),
];
