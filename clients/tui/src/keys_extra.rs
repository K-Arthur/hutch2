use crate::keys::KeyEntry;

const fn entry(key: &'static str, action: &'static str) -> KeyEntry {
    KeyEntry { key, action }
}

pub const ACTIONS: [(&str, &str); 11] = [
    ("switch bot", "open the bot picker for a new chat"),
    ("new chat", "start a fresh chat"),
    ("model selection", "open the router's models"),
    ("search", "search chats, bots, runs, files and memory"),
    ("help", "open the keyboard map"),
    ("posture", "open permission posture switcher"),
    ("theme", "cycle colour theme"),
    ("compact", "toggle compact / full density"),
    ("private", "start a private unsaved chat"),
    ("clear", "clear the composer"),
    ("bot settings", "open settings for the active bot"),
];

pub const GO_TO_ENTRIES: [(&str, &str); 14] = [
    ("1", "Main chat"),
    ("2", "Activity"),
    ("3", "Assistants"),
    ("4", "All bots"),
    ("5", "Chat history"),
    ("6", "Search"),
    ("7", "Feed"),
    ("8", "Routines"),
    ("9", "Files"),
    ("0", "Settings"),
    ("p", "Providers"),
    ("t", "Themes"),
    ("o", "Conversations"),
    ("k", "Bot packages"),
];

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

pub const HELP_LEFT_GRID: [(&str, &str); 11] = [
    ("ctrl+k", "command palette"),
    ("ctrl+p", "switch chat or bot"),
    ("ctrl+n", "new chat"),
    ("ctrl+shift+p", "new private chat"),
    ("ctrl+.", "spend overlay"),
    ("ctrl+shift+e", "engine controls"),
    ("ctrl+b", "toggle sidebar"),
    ("ctrl+g", "go to a section"),
    ("ctrl+m", "model selection"),
    ("ctrl+tab / alt+↓", "next chat tab"),
    ("esc", "back out · stop run"),
];

pub const HELP_RIGHT_GRID: [(&str, &str); 11] = [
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
    ("?", "full keyboard map"),
];

pub const CREATOR: &[KeyEntry] = &[
    entry("1 / 2 / 3 / tab", "switch Jobs, Queue, Workflows"),
    entry("j / k or arrows", "move selection"),
    entry("c", "cancel active render job"),
    entry("a / d / x", "approve, revert to draft, cancel draft"),
    entry("e", "export zero-cloud bundle"),
    entry("f / p", "cycle state / platform filter"),
    entry("enter", "run selected workflow"),
    entry("r / esc", "refresh / back (0 req/s idle)"),
];

pub const THEMES: &[KeyEntry] = &[
    entry("j / k or arrows", "move between themes"),
    entry("enter", "apply and save the selected theme"),
    entry("/", "filter themes by name"),
    entry("r", "reset to Hutch Dark"),
    entry("1-6 / tab", "switch settings tabs"),
    entry("esc", "clear filter; else back"),
];

pub const COMPUTER: &[KeyEntry] = &[
    entry("k", "check this computer again"),
    entry("a", "show the next agent's access"),
    entry("space", "turn this agent's browser on or off"),
    entry("s", "stop the first browser open now"),
    entry("enter", "open the live session"),
    entry("1-6 / tab", "switch settings tabs"),
    entry("esc", "back"),
];

pub const COMPUTER_LIVE: &[KeyEntry] = &[
    entry("s", "stop the first browser open now"),
    entry("t", "take over the first browser open now"),
    entry("h", "hand back the browser you control"),
    entry("space / p", "pause or resume the first browser"),
    entry("r", "read sessions and the run timeline again"),
    entry("esc", "back to Settings · Computer use"),
];

pub const CONVERSATIONS: &[KeyEntry] = &[
    entry("j / k or arrows", "move between conversations"),
    entry("enter", "open the conversation"),
    entry("n / g", "new direct conversation / new group"),
    entry("f", "next kind: all, direct, groups, jobs"),
    entry("a", "show archived conversations, or not"),
    entry("/", "filter by title or last message"),
    entry("i", "bring in this terminal's older chats"),
    entry("esc", "back"),
];

pub const CONVERSATION: &[KeyEntry] = &[
    entry("enter", "send, or run a /action"),
    entry("@", "address a member; tab or enter inserts"),
    entry("alt+up / alt+down", "pick a message"),
    entry(
        "space (empty composer)",
        "mark the picked message for a hand-off",
    ),
    entry("/handoff @agent task", "hand the marked messages to a job"),
    entry(
        "/add /remove /lead @agent",
        "change who is in a group and who leads",
    ),
    entry(
        "/answers lead|mentions /rename /archive /stop",
        "group rule, title, archive, stop",
    ),
    entry("alt+p", "open the conversation a job came from"),
    entry(
        "esc",
        "clear marks, then the draft, then stop turns, then back",
    ),
];

pub const PACKAGES: &[KeyEntry] = &[
    entry("j / k or arrows", "move between packages"),
    entry("i", "review and install a package file"),
    entry("u", "accept the offered update"),
    entry("e", "export chosen agents as a signed package"),
    entry("x", "remove: archive its agents and conversation"),
    entry("esc", "back to Assistants"),
];

pub const ASSISTANTS: &[KeyEntry] = &[
    entry("j / k / h / l", "move between bots"),
    entry("enter", "open a chat with the bot"),
    entry("c", "open bot settings"),
    entry("a", "review the bot's pending approval"),
    entry("n", "create a new bot"),
    entry("t", "add an agent from a template"),
    entry("d", "duplicate the selected agent"),
    entry("x", "archive the selected agent"),
    entry("v", "archived agents; r restores"),
    entry("m", "message the agent in a direct conversation"),
    entry("e", "edit the agent's job, instructions and delegates"),
    entry("p", "bot packages"),
    entry("esc", "back"),
];

const INSTRUCTIONS: &[KeyEntry] = &[
    entry("tab", "job, instructions, delegates"),
    entry(
        "enter",
        "new line in the instructions; saves on the job line",
    ),
    entry("space", "pick or drop a delegate (up to 3)"),
    entry("ctrl+s", "save what changed"),
    entry("esc", "close; twice when there are unsaved edits"),
];

/// Help for the agents, conversations and bot-package screens.
pub fn abc_section(screen: crate::app::Screen) -> Option<(&'static str, &'static [KeyEntry])> {
    use crate::app::Screen;
    match screen {
        Screen::Conversations => Some(("Conversations", CONVERSATIONS)),
        Screen::Conversation => Some(("Conversation", CONVERSATION)),
        Screen::BotPackages => Some(("Bot packages", PACKAGES)),
        Screen::AgentInstructions => Some(("Agent instructions", INSTRUCTIONS)),
        _ => None,
    }
}
