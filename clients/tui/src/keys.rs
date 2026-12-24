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

pub use crate::keys_extra::{ACTIONS, GO_TO_ENTRIES};

pub const GLOBAL: &[KeyEntry] = &[
    entry("ctrl+k", "command palette"),
    entry("ctrl+p", "switch chat or bot"),
    entry("ctrl+n", "new chat"),
    entry("ctrl+shift+p", "new private chat"),
    entry("ctrl+e", "switch density: full or compact"),
    entry("ctrl+b", "toggle sidebar"),
    entry("ctrl+g", "go to a section"),
    entry("ctrl+.", "spend overlay"),
    entry("ctrl+m", "model selection"),
    entry("ctrl+shift+m", "quick model picker for next run"),
    entry("ctrl+shift+a", "permission posture switcher"),
    entry("ctrl+,", "settings"),
    entry("ctrl+shift+t", "cycle theme"),
    entry("ctrl+shift+e", "engine controls and diagnostics"),
    entry("ctrl+/", "help"),
    entry("ctrl+c", "stop the run; second press offers quit"),
    entry("q", "quit, from the palette or help overlay"),
    entry("esc", "back out one level; stop a running run"),
];

pub const GLOBAL_QUESTION: &[KeyEntry] = &[
    entry("ctrl+k", "command palette"),
    entry("ctrl+p", "switch chat or bot"),
    entry("ctrl+n", "new chat"),
    entry("ctrl+shift+p", "new private chat"),
    entry("ctrl+e", "switch density: full or compact"),
    entry("ctrl+b", "toggle sidebar"),
    entry("ctrl+g", "go to a section"),
    entry("ctrl+.", "spend overlay"),
    entry("ctrl+m", "model selection"),
    entry("ctrl+shift+m", "quick model picker for next run"),
    entry("ctrl+shift+a", "permission posture switcher"),
    entry("ctrl+,", "settings"),
    entry("ctrl+shift+t", "cycle theme"),
    entry("ctrl+shift+e", "engine controls and diagnostics"),
    entry("ctrl+/ / ?", "help"),
    entry("ctrl+c", "stop the run; second press offers quit"),
    entry("q", "quit, from the palette or help overlay"),
    entry("esc", "back out one level; stop a running run"),
];
pub const VOICE: &[KeyEntry] = &[
    entry("alt+v / /voice", "start or end real-time voice mode"),
    entry(
        "ctrl+space / /voice talk",
        "push-to-talk: press to talk, press again to send",
    ),
    entry("alt+m / /voice mute", "mute or unmute the microphone"),
    entry(
        "alt+i / /voice interrupt",
        "interrupt Hutch while it thinks or speaks",
    ),
];

pub const COMPOSER: &[KeyEntry] = &[
    entry("enter", "send"),
    entry("shift+enter / ctrl+j", "new line"),
    entry("/", "actions list when the composer is empty"),
    entry("@", "address a specific bot"),
    entry("tab", "complete bot, slash command or file"),
    entry("up / down", "recall earlier messages when empty"),
    entry("←/→ home/end", "move cursor by character or line edge"),
    entry(
        "ctrl+←/→, delete",
        "move by word; delete forward; ctrl+a line start",
    ),
    entry("ctrl+u / ctrl+w", "clear composer / delete word"),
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
    entry("ctrl+shift+a", "permission posture switcher"),
    entry("ctrl+m", "model selection for the current bot"),
    entry("ctrl+shift+m", "same, for the run about to start"),
];

pub const HANDOFF: &[KeyEntry] = &[
    entry("esc", "move focus from the composer to the stream"),
    entry("v", "view the hand-off items in full"),
];

pub const ASSISTANTS: &[KeyEntry] = &[
    entry("j / k / h / l", "move between bots"),
    entry("enter", "open a chat with the bot"),
    entry("c", "open bot settings"),
    entry("a", "review the bot's pending approval"),
    entry("n", "create a new bot"),
    entry("esc", "back"),
];

pub const ALL_BOTS: &[KeyEntry] = &[
    entry("j / k or arrows", "move between active runs"),
    entry("1-4", "filter: all, active, needs you, errors"),
    entry("enter", "open run detail"),
    entry("a", "review the focused run's pending approval"),
    entry("n", "start a new run from an interrupted run"),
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
    entry(
        "type in search",
        "search chats, bots, runs, files and memory",
    ),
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

pub const PRIVATE: &[KeyEntry] = &[
    entry("enter", "send the private message"),
    entry("ctrl+w / esc", "close the private chat; nothing is saved"),
    entry("tab", "move between composer and stream"),
    entry("ctrl+m", "choose the private provider and model"),
    entry(
        "a / c / d",
        "approve once, approve class, deny a parked approval",
    ),
    entry(
        "v / r",
        "view the record; receipts are not kept for private runs",
    ),
];

pub const FEED: &[KeyEntry] = &[
    entry("j / k or arrows", "move between cards"),
    entry("enter / o", "open the card source"),
    entry("i", "why this: source facts in place of the rail"),
    entry("x", "close the why panel"),
    entry("d", "discuss: open a draft chat"),
    entry("l", "let's do it (no plan route in this build)"),
    entry("e", "edit instructions or restore a version"),
    entry("r", "remind me later (no store in this build)"),
    entry("m", "manage stopped showing (no store in this build)"),
    entry("esc", "close panel; else back"),
];

pub const SETTINGS: &[KeyEntry] = &[
    entry("j / k or arrows", "move between settings"),
    entry("enter / space", "edit or toggle the selected setting"),
    entry("s", "save the pending change"),
    entry("tab", "next settings tab or caps field"),
    entry("1-5", "switch settings tabs"),
    entry("esc", "cancel an edit; else back"),
];

pub const THEMES: &[KeyEntry] = &[
    entry("j / k or arrows", "move between themes"),
    entry("enter", "apply and save the selected theme"),
    entry("/", "filter themes by name"),
    entry("r", "reset to Hutch Dark"),
    entry("1-5 / tab", "switch settings tabs"),
    entry("esc", "clear filter; else back"),
];

pub const PROVIDERS: &[KeyEntry] = &[
    entry("j / k or arrows", "move between configured providers"),
    entry("enter", "show provider key reference and limits"),
    entry("r", "reload live router and provider records"),
    entry("n", "add or replace a provider key"),
    entry("t", "test the selected provider key"),
    entry("x", "remove the selected provider key"),
    entry("z", "ZDR is read-only in the terminal"),
    entry("1-5 / tab", "switch settings tabs"),
    entry("esc", "back"),
];

pub const ROUTINES: &[KeyEntry] = &[
    entry("j / k or arrows", "move between routines"),
    entry("enter / o", "open the last run; else the bot"),
    entry("p", "pause or resume the assistant's routines"),
    entry("n", "new routine (not in this build)"),
    entry("esc", "back"),
];

pub const FILES: &[KeyEntry] = &[
    entry("j / k or arrows", "move between deliverables"),
    entry("enter", "read the deliverable, prompt and sources"),
    entry("o / r", "reveal in file manager (desktop action only)"),
    entry("x", "export (desktop action only)"),
    entry("esc", "back"),
];

/// The heading of the section of keys that work on every screen.
pub const GLOBAL_TITLE: &str = "Keyboard";

pub fn sections_for(screen: Screen, focus: Focus, has_handoff: bool) -> Vec<KeySection> {
    let composing = matches!(screen, Screen::Chat | Screen::Start) && focus == Focus::Composer;
    let global = if composing { GLOBAL } else { GLOBAL_QUESTION };
    let mut sections = vec![
        KeySection {
            title: GLOBAL_TITLE,
            entries: global,
        },
        KeySection {
            title: "Voice mode",
            entries: VOICE,
        },
    ];
    push_screen_sections(&mut sections, screen, has_handoff, composing);
    sections.push(KeySection {
        title: "Chat tabs",
        entries: crate::keys_extra::TABS,
    });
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
        Screen::Start => {
            push_composer_if(sections, composing);
            sections.push(KeySection {
                title: "Start",
                entries: crate::keys_extra::FIRST_RUN,
            });
        }
        Screen::FirstRun => {
            push_composer_if(sections, composing);
            sections.push(KeySection {
                title: "First run",
                entries: crate::keys_extra::FIRST_RUN,
            });
        }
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
        Screen::Feed => Some(("Feed", FEED)),
        Screen::Settings => Some(("Settings", SETTINGS)),
        Screen::Themes => Some(("Themes", THEMES)),
        Screen::Providers => Some(("Providers", PROVIDERS)),
        Screen::Routines => Some(("Routines", ROUTINES)),
        Screen::Files => Some(("Files", FILES)),
        Screen::Creator => Some(("Creator studio", crate::keys_extra::CREATOR)),
        Screen::PrivateChat => Some(("Private chat", PRIVATE)),
        Screen::BotSettings => Some(("Bot settings", crate::keys_extra::BOT_SETTINGS)),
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
