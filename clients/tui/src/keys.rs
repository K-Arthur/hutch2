use crate::app::{Focus, Screen};

#[derive(Clone, Copy, Debug)]
pub struct KeyEntry {
    pub key: &'static str,
    pub action: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct KeySection {
    pub title: &'static str,
    pub entries: &'static [KeyEntry],
}

const fn entry(key: &'static str, action: &'static str) -> KeyEntry {
    KeyEntry { key, action }
}

pub const ACTIONS: [(&str, &str); 5] = [
    ("switch bot", "open the bot picker for a new chat"),
    ("new chat", "start a fresh chat"),
    ("model selection", "open the router's models"),
    ("search", "search chats, bots, runs and memory"),
    ("help", "open the keyboard map"),
];

pub const GO_TO_ENTRIES: [(&str, &str); 6] = [
    ("1", "Main chat"),
    ("2", "Activity"),
    ("3", "Assistants"),
    ("4", "All bots"),
    ("5", "Chat history"),
    ("6", "Search"),
];

pub const GLOBAL: &[KeyEntry] = &[
    entry("ctrl+k", "command palette"),
    entry("ctrl+p", "switch chat or bot"),
    entry("ctrl+n", "new chat"),
    entry("ctrl+b", "toggle sidebar"),
    entry("ctrl+g", "go to a section"),
    entry("ctrl+.", "spend overlay"),
    entry("ctrl+m", "model selection"),
    entry("ctrl+shift+t", "cycle theme"),
    entry("ctrl+/", "help"),
    entry("ctrl+c", "stop the run; second press offers quit"),
    entry("q", "quit, from the palette or help overlay"),
    entry("esc", "back out one level; stop a running run"),
];

pub const GLOBAL_QUESTION: &[KeyEntry] = &[
    entry("ctrl+k", "command palette"),
    entry("ctrl+p", "switch chat or bot"),
    entry("ctrl+n", "new chat"),
    entry("ctrl+b", "toggle sidebar"),
    entry("ctrl+g", "go to a section"),
    entry("ctrl+.", "spend overlay"),
    entry("ctrl+m", "model selection"),
    entry("ctrl+shift+t", "cycle theme"),
    entry("ctrl+/ / ?", "help"),
    entry("ctrl+c", "stop the run; second press offers quit"),
    entry("q", "quit, from the palette or help overlay"),
    entry("esc", "back out one level; stop a running run"),
];

pub const COMPOSER: &[KeyEntry] = &[
    entry("enter", "send"),
    entry("shift+enter / ctrl+j", "new line"),
    entry("/", "actions list when the composer is empty"),
    entry("up / down", "recall earlier messages when empty"),
    entry("ctrl+e", "expand the composer"),
    entry("esc", "stop the running run; else clear the composer"),
];

pub const STREAM: &[KeyEntry] = &[
    entry("j / k or arrows", "move between blocks"),
    entry("enter / o", "open or toggle the focused block"),
    entry("x", "collapse or expand the focused block"),
    entry("r", "open receipts for the focused run"),
    entry("d", "open the diff on a coding run"),
    entry("s", "stop the focused run"),
    entry("g / shift+g", "jump to newest / oldest block"),
    entry("pgup / pgdn", "move a screenful"),
];

pub const APPROVALS: &[KeyEntry] = &[
    entry("a", "approve once"),
    entry("c", "approve class, only when offered"),
    entry("d", "deny"),
    entry("v", "view the full record"),
    entry("r", "open the receipts behind this run"),
    entry("tab", "move between a batch's items"),
    entry("A", "approve the whole batch"),
    entry("esc", "leave the card without deciding"),
];

pub const OVERLAYS: &[KeyEntry] = &[
    entry("j / k or arrows", "move in lists"),
    entry("enter", "choose"),
    entry("type to filter", "palette, switcher, history, search"),
    entry("x", "revoke on the standing rules list"),
    entry("e", "edit on the spend overlay and a standing rule"),
    entry("pgup / pgdn", "page through a list or record"),
    entry("esc", "close the overlay"),
];

pub const POSTURE_MODELS: &[KeyEntry] = &[
    entry("ctrl+m", "model selection for the current bot"),
    entry("ctrl+shift+m", "same, for the run about to start"),
];

pub const HANDOFF: &[KeyEntry] = &[
    entry("esc", "move focus from the composer to the stream"),
    entry("v", "view the hand-off items in full"),
];

pub const ASSISTANTS: &[KeyEntry] = &[
    entry("j / k or arrows", "move between bots"),
    entry("enter", "open a chat with the bot"),
    entry("a", "review the bot's pending approval"),
    entry("esc", "back"),
];

pub const ALL_BOTS: &[KeyEntry] = &[
    entry("j / k or arrows", "move between active runs"),
    entry("enter", "open run detail"),
    entry("a", "review the focused run's pending approval"),
    entry("esc", "back"),
];

pub const RUNS: &[KeyEntry] = &[
    entry("j / k or arrows", "move between runs"),
    entry("enter", "open run detail"),
    entry("r", "open run detail at receipts"),
    entry("esc", "back"),
];

pub const MODELS: &[KeyEntry] = &[
    entry("j / k or arrows", "move between models"),
    entry("enter", "select the model for the current bot"),
    entry("r", "reload live provider metadata"),
    entry("esc", "back"),
];

pub const HISTORY: &[KeyEntry] = &[
    entry("j / k or arrows", "move between chats"),
    entry("enter", "resume the chat"),
    entry("type in filter", "narrow the chat history"),
    entry("esc", "clear the filter; else back"),
];

pub const SEARCH: &[KeyEntry] = &[
    entry("j / k or arrows", "move between results"),
    entry("enter", "open the result in place"),
    entry("type in search", "search chats, bots, runs and memory"),
    entry("esc", "clear the query; else back"),
];

pub const ACTIVITY: &[KeyEntry] = &[
    entry("j / k or arrows", "move in the focused list"),
    entry("tab", "switch between stream and rules"),
    entry("x", "revoke a standing rule, y confirms"),
    entry("e", "edit a standing rule"),
    entry("enter", "open the focused run"),
    entry("esc", "back"),
];

pub const RUN_DETAIL: &[KeyEntry] = &[
    entry("j / k or arrows", "move steps or receipts"),
    entry("enter / o", "open the focused record"),
    entry("r", "switch to receipts"),
    entry("tab", "switch list"),
    entry("v", "full record"),
    entry("esc", "back"),
];

pub const CODING: &[KeyEntry] = &[
    entry("j / k or arrows", "scroll the record-derived diff"),
    entry("pgup / pgdn", "page the diff"),
    entry("enter / o", "open the full diff"),
    entry("r", "open run detail and receipts"),
    entry("esc", "back"),
];

pub fn sections_for(screen: Screen, focus: Focus, has_handoff: bool) -> Vec<KeySection> {
    let composing = matches!(screen, Screen::Chat | Screen::Start) && focus == Focus::Composer;
    let global = if composing { GLOBAL } else { GLOBAL_QUESTION };
    let mut sections = vec![KeySection {
        title: "Keyboard",
        entries: global,
    }];
    push_screen_sections(&mut sections, screen, has_handoff, composing);
    sections.push(KeySection {
        title: "Overlays",
        entries: OVERLAYS,
    });
    sections.push(KeySection {
        title: "Posture and models",
        entries: POSTURE_MODELS,
    });
    sections
}

fn push_screen_sections(
    sections: &mut Vec<KeySection>,
    screen: Screen,
    has_handoff: bool,
    composing: bool,
) {
    match screen {
        Screen::Start | Screen::FirstRun => push_composer_if(sections, composing),
        Screen::Chat => push_chat_sections(sections, composing, has_handoff),
        other => push_other_screen(sections, other),
    }
}

fn push_composer_if(sections: &mut Vec<KeySection>, composing: bool) {
    if composing {
        sections.push(KeySection {
            title: "Composer",
            entries: COMPOSER,
        });
    }
}

fn push_chat_sections(sections: &mut Vec<KeySection>, composing: bool, has_handoff: bool) {
    push_composer_if(sections, composing);
    sections.push(KeySection {
        title: "Stream and runs",
        entries: STREAM,
    });
    sections.push(KeySection {
        title: "Approvals",
        entries: APPROVALS,
    });
    if has_handoff {
        sections.push(KeySection {
            title: "Hand-off",
            entries: HANDOFF,
        });
    }
}

fn push_other_screen(sections: &mut Vec<KeySection>, screen: Screen) {
    let section = match screen {
        Screen::Assistants => Some(("Assistants", ASSISTANTS)),
        Screen::AllBots => Some(("All bots", ALL_BOTS)),
        Screen::Runs => Some(("Runs in this chat", RUNS)),
        Screen::Models => Some(("Model selection", MODELS)),
        Screen::History => Some(("Chat history", HISTORY)),
        Screen::Search => Some(("Search", SEARCH)),
        Screen::Activity => Some(("Activity", ACTIVITY)),
        Screen::RunDetail => Some(("Run detail", RUN_DETAIL)),
        Screen::Coding => Some(("Coding run", CODING)),
        _ => None,
    };
    if let Some((title, entries)) = section {
        sections.push(KeySection { title, entries });
    }
}

pub fn help_line_count(screen: Screen, focus: Focus, has_handoff: bool) -> usize {
    sections_for(screen, focus, has_handoff)
        .iter()
        .map(|section| section.entries.len() + 2)
        .sum::<usize>()
        .saturating_sub(1)
}
