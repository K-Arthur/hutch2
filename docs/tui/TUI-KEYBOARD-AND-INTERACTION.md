# Hutch TUI: keyboard and interaction

## How keys are shown

A key you can press is drawn as a chip (TUI/KeyChip): raised surface, medium weight, the key name only. Prose never names a bare key inline; a hint line is a row of chips with plain labels. Approval actions use the same chips at button size. Reference tables (the help overlay, this map) may list keys in a headed Key column. The full standard is in TUI-MOTION-AND-ACCESSIBILITY.md. spec

Written Dec 15, 2026, alongside the TUI design build in Figma (page "08 TUI"). This is the source the Help overlay and every component's hint lines are drawn from. If a hint printed on a component disagrees with this doc, the doc wins and the component gets fixed. Keys are written for a standard terminal; macOS reads ctrl as written (the TUI does not use cmd, which the terminal owns).

## Principles

- Everything reachable by keyboard. No action exists only behind a mouse or a slash command.
- Esc always backs out one level: stop a run, close an overlay, leave a mode. It never quits the app.
- One key does one thing per context, and the context is always visible (status bar posture, composer mode line, private frame).
- Approval keys are letters, never Enter. Enter in an approval does nothing, so a stray keystroke cannot approve.
- The keys a screen honors are printed on that screen. Nobody has to memorise this doc.

## Global

| Key | Action |
|---|---|
| ctrl+k | Command palette (commands, bots, chats, files in one search) |
| ctrl+p | Switch chat or bot (quick switcher) |
| ctrl+n | New chat |
| ctrl+shift+p | New private chat |
| ctrl+b | Toggle the sidebar |
| ctrl+g | Go to: Feed, Activity, Assistants, Routines, Files (then a number or letter) |
| ctrl+. | Spend overlay |
| ctrl+shift+t | Cycle theme (the palette command "Theme: name" jumps to one; see TUI-THEMES.md) |
| ctrl+shift+e | Engine controls and diagnostics (also the palette command "Engine controls and diagnostics") |
| alt+v or /voice | Toggle hands-free real-time voice mode on this computer's microphone |
| ctrl+space or /voice talk | Press-to-talk: press to start, press again to send (starts quick dictation when idle) |
| alt+m or /voice mute | Mute or unmute the active voice session |
| alt+i or /voice interrupt | Interrupt / barge-in: cancel speech and the active voice run |
| ctrl+/ or ? | Help overlay (the full keyboard map) |
| ctrl+c | First press stops the current run; second press, with nothing running, offers quit |
| q | Quit, only from the palette or help overlay, never from the stream |
| esc | Back out one level; stops a running run when the composer is focused |

## Chat tabs

Open public chats are tabs on the main chat; the tab strip appears when more than one public chat is open and marks pending approvals (`◐`), working runs (`●`), failed or interrupted runs, and unseen activity (`•`). Private chats are never tabs and are never persisted.

| Key | Action |
|---|---|
| ctrl+tab / ctrl+shift+tab | Next / previous open chat tab |
| alt+down / alt+up, ctrl+alt+down / ctrl+alt+up | Same navigation (desktop aliases) |
| alt+1..9 | Jump to an open chat tab by position |
| ctrl+shift+w | Close the current chat tab; the Main chat tab stays pinned and an unsent new-chat draft is kept |
| ctrl+alt+t | Reopen the last closed chat tab at its former position |

Open tabs persist in `$APP_DATA/desktop/tui-preferences.json`; private chat ids and titles never enter that file. `ctrl+p` remains the full chat switcher, including job chats not currently open as tabs.

## Composer

| Key | Action |
|---|---|
| enter | Send |
| shift+enter or ctrl+j | New line in the composer |
| / | Open the actions list (attach file, switch bot, set posture, private) when the composer is empty |
| @ | Address a specific bot |
| up / down | Recall earlier messages when the composer is empty |
| tab | Complete a bot name, file name, or command |
| left / right | Move the cursor by character |
| home / end | Move to the start / end of the current line |
| ctrl+left / ctrl+right, alt+left / alt+right | Move by word |
| delete | Delete the character after the cursor |
| ctrl+backspace / ctrl+delete | Delete the word before / after the cursor |
| ctrl+a | Move to the start of the current line |
| ctrl+u / ctrl+w | Clear the composer / delete the previous word |
| ctrl+e | Switch density (full or compact); a newline expands the composer automatically |
| esc | Stop the running run; if nothing is running, clear the composer |

The composer is fixed to the bottom of the chat and private panes and remains visible at every supported terminal size. Its box is one input line minimum (four rows including border and hints), grows up to four lines normally and eight lines when expanded, and is capped so its total height never exceeds `max(6, floor(terminal height / 3))` rows. When the text is taller than the visible box, the box shows the tail around the cursor with a leading ellipsis instead of clipping the cursor. On the start screen the layout keeps the composer block on its bottom anchor and drops spacing or the full logo before the composer could leave the viewport.

## Voice mode

Voice keys work from any public screen; starting voice switches to Chat. The
active session draws a two-line compact bar (state glyph and word, mode, meter,
partial/final caption) above the status line at 80x24 and larger. State,
partials and errors come only from the daemon's session SSE stream; with voice
inactive there is no bar, the idle frame is unchanged, and no polling runs.
Start errors (for example `voice_model_missing` or `voice_device_unavailable`)
show their guidance in the bar and `esc` dismisses it without changing chats.

| Key | Action |
|---|---|
| alt+v or /voice | Start or stop hands-free voice mode (stops and releases the session) |
| ctrl+space or /voice talk | Press-to-talk quick dictation; press again to send the turn |
| alt+m or /voice mute | Mute or unmute (muted shows "Muted" and blocks listening) |
| alt+i or /voice interrupt | Interrupt / barge-in while Hutch is thinking or speaking |

Terminals send Alt as an ESC prefix and ctrl+space as NUL, and report no key
release, so these are the chords that always arrive. ctrl+shift+v, ctrl+alt+m
and ctrl+alt+i remain as aliases for terminals using the kitty keyboard
protocol; the TUI does not enable that protocol itself.

## Stream and runs

| Key | Action |
|---|---|
| j / k or arrows | Move between blocks (messages, tool cards, plans) |
| enter or o | Open the focused block (receipts for a tool card, full text for a long message) |
| x | Collapse or expand the focused block |
| r | Open receipts for the focused run |
| d | Open the diff, on a coding run |
| s | Stop the focused run |
| g / shift+g | Jump to the newest / oldest block |
| enter, e, delete | On your message that has no run yet: send a refused one again, take it back to the composer, drop it (see "Your message on its way") |

## Scrolling

- Streams and the feed move by blocks, not by lines: j / k or the arrow keys step between blocks, and the focused block is shown in full where it fits.
- pgup / pgdn move a screenful at a time; the last block of the old view becomes the first of the new one, so nothing is skipped. g goes to the newest block and shift+g to the oldest; home and end are the same pair where the terminal sends them.
- Follow rule: while the newest block is focused, the view follows new arrivals as they land. As soon as you move up, the view holds your place, the status bar shows "new below" with a count, and g returns to the live edge. Nothing ever scrolls out from under the reader.
- A block taller than the screen (a long diff, a long message) scrolls line by line inside its own frame once focused: j / k move lines until the block's edge, then step to the next block. enter opens it in full where a full view exists.
- The mouse wheel scrolls by blocks too, and a click focuses the block it lands on. Lists in overlays scroll the same way: j / k move the highlight, pgup / pgdn page, and the highlight is always visible.
- With the composer still focused, pgup / pgdn and the mouse wheel scroll the transcript without stealing focus from the composer; the status bar keeps the "new below" count until the live edge is reached again. Clicking inside the actual composer box (including its grown height) returns focus to the composer; clicking the transcript focuses the stream.
- The private chat stream follows the same block and inner-block scroll rules as the main chat, including line scrolling inside a focused long message and the composer staying fixed while the private transcript scrolls. The sidebar, status bar and tab strip never scroll; the start screen is not scrollable and fits its content instead.

## Feed

| Key | Action |
|---|---|
| j / k or arrows | Move between cards |
| e | Edit the Feed instructions (daemon-owned text with version history; nothing acts on them on a schedule yet) |
| d | Discuss the focused card (opens its chat) |
| l | Unavailable in this build: reports that no plan-and-estimate route exists (nothing is started) |
| i | Why this: opens the reason panel in place of the rail (you asked for, where found, why it matched, what it cost) |
| x | Close the reason panel; the rail comes back |
| r | Unavailable in this build: reports that no feed reminder store or channel route exists |
| m | Unavailable in this build: reports that no stopped-showing store or channel route exists |
| enter or o | Open the focused card (a working card opens its job chat) |

## Approvals (the centrepiece)

Shown whenever an approval is parked, in the stream and in the approvals brief.

| Key | Action |
|---|---|
| a | Approve once |
| c | Approve class (create a standing rule), only when offered; never offered for pay, sign, delete, or a new send |
| d | Deny |
| v | View the full record (what, why, cost, policy record, receipts) |
| r | Open the receipts behind this run |
| esc | Leave the card without deciding; the approval stays parked and its expiry keeps counting |
| tab | Move between a batched brief's items; A approves the whole batch when the batch card is focused |

Expiry is always printed on the card as a countdown. An expired approval cannot be decided; the card says so and the action never runs.

## Overlays

| Key | Action |
|---|---|
| j / k or arrows | Move in lists (palette, pickers, rules) |
| enter | Choose |
| / | Filter, inside the palette and pickers |
| x | Revoke, on the standing rules list (asks once, in place, y confirms) |
| e | Edit, on the spend overlay (caps) and on a standing rule |
| esc | Close the overlay, back to where you were |

## First run

Shown until a model is connected, a workspace is set and the main assistant
exists. Each key works only while its step is still open.

| Key | Action |
|---|---|
| s or enter | Start the daemon, when it is not running |
| a | Paste a provider key; tab cycles the fourteen providers, enter connects |
| b | Paste an OpenCode Go or Command Code plan key; tab switches between the plan providers, enter connects |
| c | Look for a local model; tab cycles the local servers, 1 to 9 picks a model |
| w | Type the workspace folder path, enter saves it |
| enter | Save the assistant's name once the model and workspace are set |
| esc | Leave the current field, then back to the start screen |

A key is read from the field into the OS keychain (or, when
`HUTCH_CREDENTIAL_STORE=file` or no keychain is available, encrypted in the
`<app-data>/vault/` store with the configured Vault master key) and is never
shown again. Connecting a hosted provider
sends one test request to that provider; a local model stays on this machine.

## Posture and models

| Key | Action |
|---|---|
| ctrl+shift+a | Permission posture switcher (ask, allow reads, allow reads and writes, with the barred classes restated on the switcher) |
| ctrl+m | Model and provider picker for the current bot |
| ctrl+shift+m | Same, for the run about to start |

## Private chat

| Key | Action |
|---|---|
| ctrl+shift+p | Start a private chat (also a New chat action) |
| ctrl+m | Choose the private provider and model (preview comes from `/v1/private/model`) |
| ctrl+w | Close the private chat; nothing is saved, the screen states this before it closes |
| esc | Same as ctrl+w while in a private chat |

The private frame is always labelled "Private, not saved". If a cloud model is in use, the frame names the provider before the first message is sent.

## Your message and the bot's work

Your message and the bot's reply used to be two filled blocks with the same
outline, and the fill alone is only 1.05 to 1.40 : 1 apart across the themes, so
the word "You" was the only real difference. They are now told apart by shape,
label and position, never colour alone (design: Figma, TUI page, "Telling your
messages from the bot's work").

| | Your message | The bot's work |
|---|---|---|
| Rail | heavy `┃` in the primary colour, bold (ASCII `\|`) | thin `│` in the tertiary colour (ASCII `:`) |
| Label | `› You  12:00` (ASCII `> You`) | the bot badge and name |
| Position | at the left margin | one cell in |
| Outline | none; keeps the Raised fill | none on the reply; tool calls keep their card, indented behind the same rail |

Compact lines carry the same rails, so at 80x24 a message is `┃ › You  12:00  text`
and a reply is `│ ✓ Hutch  text`. A folded run of tool calls sits behind the thin
rail as well, so tool work and the reply read as one run of agent work. A
focused block draws its rail in the Focus colour on a Panel cell beside the
Selection fill. Focus on Selection is only 2.74 : 1 in Nord, but Focus on Panel
is on the contrast bar for every theme.

In ASCII mode your rail `|` looks like the side border of an approval card; the
`>` prompt on the first row and the bold weight are what set it apart, so it
is the weakest of the three cues there.

Both rails use theme roles, so every theme follows. Your rail measures at least
3.06 : 1 on the Raised fill (lowest: Solarized Dark) and the thin rail at least
3.20 : 1 on Panel (lowest: Rose Pine) across all 18 shipped themes; a test fails
if a theme drops under the 3 : 1 a boundary needs.

### Your message on its way

Your message says where it is until a run exists for it:

| State | Looks like | Keys on the message |
|---|---|---|
| Sending | `sending` after "You", from the send until the channel answers | none (it is a moment) |
| Queued | `queued` after "You", at the end of the stream, while a run is going | `e` take it back to the composer, `delete` cancel it |
| Send failed | `send failed` after "You", the reason on its own line, and the keys | `enter` send it again, `e` take it back to the composer, `delete` discard it |

The word is always there, so the state never rests on colour alone; both use
colours that clear 3 : 1 on the Raised fill in all 18 themes. A refused message
is no longer shown as if it had been sent: it is not part of the run's
transcript, because there is no run. After a refusal, `esc` from an empty
composer focuses it and `enter` sends it again (to the same bot, if it began with
`@bot`). A message queued behind a refused one waits until the refused one is dealt
with, and both are forgotten when you open another chat. They are never folded to
one line, even in compact density. Taking it back with `e` never
overwrites what you have typed (it says so and leaves both where they are), and
sending anything else replaces a refused message (it stays in the composer's
up-arrow history). While a run is going, `esc` stops the run, so focus a queued
message with a click, then `e` or `delete`. Only one message can be queued: a
second is refused with a notice (what you typed stays in the composer) until the
first has gone out, been taken back or cancelled. A queued message that goes out
when the run ends leaves what you are typing ahead alone.

The design used `esc` for discard and cancel. `esc` already stops a running run
and leaves the stream, so `delete` is used instead. These states are small local
facts about a message that has no run yet; the moment a run exists the
transcript is the record and they are gone.

Not built: the long paste folded into the message (`enter expand`, `e edit`).

## Engine controls and diagnostics (added Dec 23, 2026)

`ctrl+shift+e` (or the palette command "Engine controls and diagnostics") opens the engine overlay against `/v1/daemon/status`. `/export md|json [path]` in the chat composer and the palette commands "Export this chat as Markdown"/"Export this chat as JSON" write a transcript export to `<app-data>/exports/` (or `HUTCH_TUI_EXPORT_DIR`, or the given path) and show the exact path; private chats refuse unless a run is live.

| Key | Action |
|---|---|
| j / k or arrows | Move between Start, Stop, Restart and Refresh |
| enter | Run the selected action; unavailable actions stay visibly disabled and say why |
| r | Re-read `/v1/daemon/status` and the log path |
| esc | Close the overlay |

The diagnostics block below the actions shows the daemon state, word, detail, pid, restart count, log path and any recorded failure with its log tail. Start and Stop use `/v1/daemon/start` and `/v1/daemon/stop`; Restart stops and then starts.

Which actions are available depends on the engine state, so there is always a next step:

| Engine state | Start | Stop | Restart |
|---|---|---|---|
| none yet or `stopped` | yes | no | no |
| `running` or `starting` | no | yes | yes |
| `unreachable` | no | yes | yes |
| `crashed` | yes | yes | yes |

Refresh is always available. The daemon normally restarts a dead engine process by itself within about a second, so `unreachable` is usually brief. The Start screen still focuses its Start action when the engine is stopped or crashed.

## Screen actions added Dec 23, 2026

| Screen | Key | Action |
|---|---|---|
| Feed editor | tab / shift+tab | Move between content, label and earlier versions |
| Feed editor | ctrl+s | Save through `PUT /v1/feed/instructions`; the daemon keeps every version |
| Feed editor | enter (earlier versions) | Restore the selected version through `/v1/feed/instructions/restore` |
| Feed editor | esc | Close without saving. With unsaved text the first press asks ("You have unsaved edits · Esc again to discard them · ctrl+s saves"); a second press discards, any other key withdraws the question |
| Feed editor | r or enter (earlier versions) | With unsaved text the first press asks before replacing it; press again to restore |
| Feed editor | cursor | A filled cell marks the cursor; long lines scroll sideways so the cursor stays visible |
| Routines | p or space | Pause or resume the selected routine's assistant through `PATCH /v1/bots/{id}` (`paused`); paused assistants start nothing on their own |
| Providers | n | Add or replace an API or plan key through the daemon; tab changes provider, enter connects (one test per press), esc cancels. A key the daemon cannot connect shows the reason in the overlay |
| Providers | t / x / r | Test the stored key, remove it, or reload live provider and router records |
| Search | type | Searches chats, bots, runs, files and memory; private chats never appear |
| Search | enter on a file | Opens that file by its id, so a changed Files list cannot open a different one; a file that is gone says "that file is no longer in Files" |
| Files (HTML deliverable) | enter | Shows the HTML source read-only with the note "HTML preview is available in the Desktop Files panel; showing source." The TUI never renders HTML/CSS/JS or launches a browser implicitly |

## Action icons

Every action class has its own glyph, so a stream can be scanned by shape before it is read. Order on a card is always: state glyph first (working, parked, done, denied), then the action icon, then the word. An icon never appears without its word, and colour never carries the meaning alone. On a terminal without these glyphs, the fallback is the bracketed letter in the last column.

| Icon | Action class | Fallback |
|---|---|---|
| ≡ | read (file.read, memory read) | [r] |
| ✎ | write (file.write) | [w] |
| ± | edit (patch, diff apply) | [e] |
| ⌫ | delete | [x] |
| → | move or rename | [m] |
| ⌕ | internet search | [s] |
| ⇩ | fetch (net.fetch) | [f] |
| ↑ | send (net.send, messages) | [n] |
| ❯ | shell or command run | [>] |
| ☰ | plan or step list | [p] |
| ✦ | memory write | [y] |
| $ | cost or spend record | [$] |
| ↻ | routine or scheduled run | [u] |
| ⊞ | group or batch operation | [g] |

## Agents, chats, sessions and runs

The model the TUI shows, in the product's own terms:

- A **bot** (agent) is a named assistant with its own job, model, tools, schedule and memory. Bots are listed in the sidebar and on the Assistants screen (TUI/BotCard), each with a presence state read from its runs: working, waiting on you, done, failed, idle. Presence is never set by a timer; it comes from the store.
- A **chat** belongs to one bot. Kinds: the main chat, job chats (one per job, often started from the main chat or a Feed card), and private chats. The switcher (ctrl+p, TUI/ChatSwitcher) groups chats by bot and shows each chat's live state; a private chat appears only as "Private chat · not saved" with no preview, and private chats never appear in search or the palette results.
- A **session** is a chat's live connection to the daemon. The conversation header (TUI/ConversationHeader) states the chat kind, where it started, its session state and its run count, so a resumed chat never silently pretends to be fresh.
- The **start screen** (Screen 14) shows the daemon's state in the channel's own words (running, starting, stopped, crashed) with its state glyph. When the state is stopped or crashed, the Start action is focused and Enter starts the daemon; there is no global start key, and Enter does this only while that action is focused on the start screen.
- A **run** is one piece of work inside a chat. The runs list (TUI/RunList) shows every run with its state and cost; an interrupted run is marked interrupted and can be reviewed, never quietly shown as done. Receipts (r) belong to runs, not chats.
- A **hand-off** starts a job chat: Hutch passes only the declared items and the job chat opens with the hand-off card (TUI/HandoffCard) listing exactly what was passed. Nothing else from the source chat is visible to the job's bot unless the user allows it, and that allowance is configuration, shown on the bot card's memory line.
- Several bots can work at once. The all-bots Activity view (Screen 13) is the manager view: one row per active run across bots, parked items called out, failures and interruptions stated plainly.
- Addressing: @ in the composer sends the message to a named bot in the current chat's context; ctrl+n starts a new chat and asks which bot; a Feed card's "Let's do it" opens a job chat through the plan-and-estimate step, with the hand-off card shown before anything runs.

## Mouse and terminal behaviour

- Mouse is optional: click focuses a block, the wheel scrolls, selection copies. Nothing requires it.
- The TUI restores the terminal on exit (alternate screen, cursor, bracketed paste on).
- Resize redraws to the new cell grid. Below 100 columns the layout condenses: the sidebar hides and the status bar becomes one line. Below 80 by 24 the client shows a one-time minimum-size notice instead of the layout, and returns to the layout when the terminal grows back.
- No animation. A working state is a glyph and a word; the only motion is text arriving.

## Composer states (added Dec 15, 2026, review round)

The composer has three designed states, drawn as the components TUI/Composer (default), TUI/ComposerFocused and TUI/ComposerLive.

- Default: the resting box. Line border, quiet prompt, no cursor. Shown wherever the composer is not the focus.
- Focused: the border takes the focus colour at full weight, the prompt mark turns primary and bold, and the block cursor stands after the text. This is the state on the main chat and the start screen: opening Hutch puts you here, ready to type. Focus is never colour alone; the border weight and the cursor carry it too.
- Live: while a run streams, the prompt mark becomes the working glyph and the input line reads as a note about the run (bot, step, that you can type ahead). The stop key in the hint bar turns warning coloured. Typing during a run queues the message; it sends when the run ends or when you stop the run.

## Compact density and folded tool calls (added Dec 15, 2026)

- ctrl+e switches density between full and compact. Compact is a view, not different data.
- In compact, a finished run folds to one group line: state glyph, tool call count, the per-class counts with their action icons, the run cost and duration, and the show key. Enter on the line opens the full cards; Enter again folds them.
- Inside a live run, each finished step folds into the group line as the next step starts. The running step is always a full card.
- Failed and parked steps never fold, in any density. An approval is never hidden inside a group line.
- Messages fold to one line in compact, with the full text one Enter away.

## Performance mode (added Dec 15, 2026)

A Settings choice (and a palette command, "Performance mode"), for anyone who wants the machine quiet over the experience rich. When it is on: no pulse, no blinking cursor, no attention cycle; streamed text lands in chunks instead of per token; the sidebar updates on state changes only; older history pages in instead of staying drawn; compact density turns on with it. Reduced motion from the system is always respected first; performance mode is a choice on top of it, never a requirement.
