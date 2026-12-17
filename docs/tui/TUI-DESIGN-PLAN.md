# Hutch TUI: design plan

Drafted Dec 15, 2026, at Kevin's direction. Status: build started Dec 15, 2026 on Kevin's go. Scope of this plan: the design phase only, in the existing Figma file. A build slice for the TUI client itself comes later and is not specced here.

Build log, Dec 15, 2026, round 1: page "08 TUI" created in the Figma file (page id 431:2). Built: Foundations frame (grid, glyphs, C5 colour roles bound to the file's variables); components TUI/StatusBar, TUI/MessageBlock, TUI/Composer, TUI/Sidebar, TUI/ToolCard (variant set: Running, Parked, Done, Denied), TUI/ApprovalPrompt (delete form, no approve-class by rule); Screen 01, main chat with a live run, dark, 120 by 40. Audit: all nodes verified on the 08 TUI page, zero overflow and zero top-level overlap after one fix round (helper rows carried Figma's default white fill; cleared, 33 frames), full-frame screenshots reviewed. Build log, Dec 15, 2026, round 2 (same day, Kevin said proceed and asked for the keyboard shortcuts to be accounted for): all remaining components built (ReceiptsView, DiffBlock, PlanBlock, ApprovalBarred, ApprovalBatch, StandingRules, CommandPalette, ModelPicker, PostureSwitcher, HelpOverlay, SpendOverlay, PrivateWarning, StatePanel set with Empty, Offline and Interrupted variants, StreamingIndicator), 20 components and sets in total. Screens composed: 02 Approvals moment, 03 Activity and rules, 04 Feed, 05 Spend overlay open, 06 Coding run with diff, 07 Private chat, 08 Compact 80 by 24 with the sidebar hidden, and 01L, the light variant of Screen 01 produced by switching the frame's variable mode, which proves the whole surface themes from the C5 variables. Full-page audit after round 2: 11 top-level frames, zero overflow, zero top-level overlap, every component present; screenshots of screens 02, 06, 08 and 01L reviewed and filed in ~/workspace/hutch-reboot/tui/. The keyboard map lives in TUI-KEYBOARD-AND-INTERACTION.md and the Help overlay is drawn from it. Still open: a first-run/connect screen composition (the paths are in S2.7's design), per-screen spec cards in the file, and light variants of the remaining screens if Kevin wants them.

Build log, Dec 15, 2026, round 3 (agents, chats, sessions): components TUI/ChatSwitcher, TUI/BotCard, TUI/HandoffCard, TUI/ConversationHeader and TUI/RunList built (25 components and sets in total), and screens 09 Chat switcher open, 10 Job chat with hand-off, 11 Assistants roster, 12 Runs in this chat, 13 All bots at once. The agents, chats, sessions and runs model is written into TUI-KEYBOARD-AND-INTERACTION.md. Audit after round 3: 16 top-level frames, zero top-level overlap, one overflow found in the StreamingIndicator and fixed, Scout's waiting state recoloured to warning on Screen 11; screenshots of screens 09, 10, 11 and 13 reviewed and filed in ~/workspace/hutch-reboot/tui/.

Build log, Dec 15, 2026, round 4 (action icons, at Kevin's ask): a 14-glyph action icon set (read, write, edit, delete, move, search, fetch, send, shell, plan, memory, cost, routine, group) added as its own frame on the page and wired into the ToolCard variants, the ReceiptsView rows and the ApprovalBatch rows, always in the order state glyph, action icon, word. The set and its ASCII fallbacks are specified in TUI-KEYBOARD-AND-INTERACTION.md. Audit: 17 top-level frames, zero overflow, zero overlap; screenshots reviewed.

Build log, Dec 15, 2026, round 5 (themes, at Kevin's ask): themes are value sets over the existing C5 roles, no new tokens created. Eight community themes were added as modes on the colour collection (Dracula, Nord, Gruvbox Dark, Solarized Dark, Tokyo Night, Catppuccin Mocha, One Dark, Monokai) before Figma's 10-mode cap stopped the rest; with Hutch Dark and Light that is 10 live-switchable themes in the file. Eight more (Ayu Dark, Rose Pine, Kanagawa, Everforest Dark, GitHub Dark, Night Owl, Palenight, Synthwave 84) are fully specified in TUI-THEMES.md and shown as specimens on the page's Themes frame; code has no mode cap, so all 18 ship as theme tables. Proof: Screen 01 cloned in Dracula and Nord, re-skinned by the mode switch alone, screenshots reviewed. Audit: 20 top-level frames, zero overflow, zero overlap. Kevin also corrected the icon set the same round: no emoji-presenting glyphs (send is now an up arrow, the warning sign is now an exclamation mark).

Build log, Dec 15, 2026, round 6 (start screen, at Kevin's ask): the TUI had no start screen; two are now built. Screen 14 Start: the mascot face tile (the in-app colony face, never the 3D), the hutch. wordmark large with the emerald full stop, tagline, live status lines (daemon connected and version, workspace, model and provider, posture and today's spend), the composer, and the shortcut hints. Screen 15 First run and connect: smaller wordmark, the four S2.7 steps (daemon found, connect a model with the three ways in, choose workspace, name the main assistant), the key entry with the keychain line. This also closes the first-run item left open since round 2. Audit: 22 top-level frames, zero overflow, zero overlap.

Correction, same round (Kevin): the first cut of Screen 14 invented a generic face tile and set the wordmark in Geist Mono, which is not the Hutch logo. The real identity was on the Mascot page all along: the Visor Hutch mark and the Lockup component (Bricolage Grotesque 800, tracking -3%, emerald period; component 16:19, mark set 16:14). Both screens now use instances of that actual Lockup component, the face tile is deleted, and the screenshots were re-taken. Rule from this: brand assets come from the file's own brand and foundation pages, never from invention.

Build log, Dec 15, 2026, round 7 (missing screens, flows, motion, accessibility, key separation; Kevin's asks): eight full screens added: 16 Model selection, 17 Chat history, 18 Search, 19 Settings, 20 Themes, 21 Routines, 22 Files, 23 Run detail and receipts. A Flows board maps the eight journeys, and every chip on it is a working prototype link (25 reactions set, click in Present mode to jump). A Motion frame specifies the only three animated behaviours (streaming reveal, presence pulse, approval attention), each with its reduced-motion form. An Accessibility frame states the WCAG 2.2 AA bar and the ARIA map; the computed contrast table lives in TUI-MOTION-AND-ACCESSIBILITY.md, and three themes' tertiary values were brightened to clear 3:1 (Tokyo Night, One Dark in the Figma modes; Palenight in its table). Key actions are now separated from prose by the TUI/KeyChip component: the composer hints, the approval prompt's decision keys, and the hint lines on screens 14 and 16 to 23 are chip rows, and the rule is written into the keyboard doc and the accessibility frame. Audit: 33 top-level frames, zero overflow, zero overlap.


## The idea

A terminal client for Hutch, designed Figma-first like the desktop and phone surfaces. It is a third face on the same product, not a coding tool with a chat box: Hutch is a personal assistant with several named bots, an approvals system, spend caps, and a daemon that runs work while you are elsewhere. The TUI has to carry all of that in text.

Design home: a new page named "TUI" in the existing file, Hutch: Design Foundation (fileKey lqUxHTLyVIWyqEMw2Fwo1G). Same C5 tokens, same mascot rules (no 3D in product; presence is small state glyphs), dark and light.

## Step 1: research pass over the four reference TUIs

Before drawing, a structured teardown of OpenCode, Claude Code, Codex CLI, and Antigravity's terminal surface, one section each: layout, input model, tool and diff presentation, permission prompts, session handling, status and cost visibility, keyboard model, theming. Each section ends with take, fix, or leave. Working notes from what is already known:

**Take**
- OpenCode: the persistent sidebar (context, files, session state always visible), the command palette as the main discovery path, theme system, session switching without losing place.
- Claude Code: the permission prompt's clarity about exactly what will run, Esc to interrupt mid-run, the todo list rendered in the stream, diff rendering that reads like a document.
- Codex CLI: approval modes as a named, visible posture (suggest, auto-edit, full) rather than hidden settings, sandbox state stated up front, /diff as a first-class review surface.
- Antigravity: the manager view over several agents at once, artifacts as the unit of finished work, moving between conversations and missions without modal traps.

**Fix (where they fail, and where Hutch can do better)**
- Cost is invisible or after the fact in all four. Hutch has cost of record per run: the TUI shows a live spend ticker per run and per day, priced as requests happen, unknown shown as unknown.
- Approval fatigue: their prompts are one-off and identical, so people stop reading. Hutch approvals carry what, why, cost, and a recommendation from the policy record, support approve once, approve class with scope and expiry, and deny, and the barred classes (pay, sign, delete, new send) are visibly never askable.
- They are single-agent and coding-only. Hutch needs a roster: several bots with presence states, job chats, hand-offs, and a Feed and Activity view, none of which map onto a code session list.
- Streaming output buries tool calls in walls of text. Hutch tool calls are cards with state (proposed, parked, running, done, denied), collapsible, with receipts one key away.
- No private mode. Hutch private chat gets a first-class terminal treatment: dashed border language becomes a persistent labelled frame, nothing saved, cloud provider warning naming the provider.
- Session resume drops context silently. Hutch shows what a resumed run's state actually is from the store, including interrupted runs marked as interrupted.

## Step 2: terminal design language

- Grid first: design on a character grid, frames sized in cells (a reference frame at 120 by 40 cells, a compact frame at 80 by 24). Components snap to cell boundaries; spacing is cells, not pixels.
- Type: Geist Mono only, two weights, a small set of sizes mapped from C5's mono roles. No proportional fonts anywhere in the TUI surface.
- Logo: the terminal form of the Lockup is the cell rendition of the Visor mark (component TUI/CellLogo): half-block characters drawn from the mark's own shapes (dome, dark visor, two eyes, three feet), coloured from the theme's primary role so every theme carries it, with a TUI-exclusive cell wordmark under it: the brand wordmark's font (Bricolage Grotesque) cannot render in a terminal, so "hutch." is drawn on the same cell grid as the mark, letters in the text role and the period in primary. Large form (mark plus cell wordmark) on the start and first-run screens; in compact frames the mark drops and the cell wordmark stays where it fits; the small form (status bar, headers) is plain mono "hutch." text with the period in primary; terminals without Unicode get the mono text only, no ASCII face. The cell mark is a rendition of the real mark, never a replacement logo, and is not used outside the terminal; the Foundations frame keeps the real Lockup as the brand reference. (Kevin's decision, Dec 15, 2026, applied in round 9.)
- Colour: C5 tokens applied as terminal colour roles (foreground, muted, accent, warn, danger, success), with the same contrast pairs S2.1 proved. Colour never carries meaning alone; every state also has a glyph and a word.
- Glyphs and borders: a defined box-drawing and state glyph set (working, waiting, done, failed, idle, parked), ASCII-safe fallbacks noted for terminals without Unicode.
- Density modes: comfortable and compact, same components, different cell padding.

## Step 3: component inventory (the Figma build list)

Frame and chrome
1. App frame (full terminal: stream, sidebar, composer, status bar composed)
2. Status bar (bot, model, provider, run state, run cost, day spend, permission posture, daemon state)
3. Sidebar (roster with presence, chat list, nav: Feed, Activity, Assistants, Routines, Files)

Stream
4. Message block (user, bot, system event)
5. Tool call card in its states (proposed, parked for approval, running, done, failed, denied)
6. Receipts view (one run's receipts, expanded from a card)
7. Diff block (for the coding lane, document-style like Claude Code's)
8. Plan and todo block (a run's steps with live state)
9. Thinking and streaming indicator (bursty-stream safe, no fake progress)

Approvals (the centrepiece)
10. Approval prompt, full form (what, why from the policy record, cost, recommendation, approve once / approve class / deny, expiry countdown)
11. Approval prompt, barred class form (shown as never askable, with the reason)
12. Batched approvals brief (low-risk items grouped, full card one key away)
13. Standing rule chip and rules list (scope, uses left, expiry, revoke)

Composer and commands
14. Composer (single line, multiline expanded, private variant with its labelled frame)
15. Command palette (commands, bots, chats, files in one search)
16. Model and provider picker
17. Permission posture switcher (Hutch's tiers in plain words)

Overlays and states
18. Help overlay (keyboard map)
19. Spend overlay (by bot, provider, day; caps editable, same honesty rules as S2.6)
20. Private chat entry and cloud warning
21. Empty, offline (daemon stopped), and interrupted-run states
22. First-run and connect state (key, subscription, local model, matching S2.7's paths)

## Step 4: screens composed from the components

About eight frames, dark first, then light for the main ones: main chat with a live run; approvals moment (the screen the product is judged by); roster and Activity; Feed in terminal form; spend overlay open; coding run with diff; private chat; compact 80 by 24 layout of the main chat. Each frame gets a spec card in the file's existing style: purpose, states, keys.

## Step 5: build order in Figma

1. Page setup: new page "TUI", grid and token check against C5.
2. Atoms: status bar, glyphs, message block, composer.
3. Cards: tool call states, approval prompts, receipts.
4. Composed screens, dark.
5. Light variants of the main screens, compact frame.
6. Audit pass before reporting: every frame on the TUI page (page ancestor checked), Auto Layout only, zero overlaps, full-frame screenshots, explicit pass or fail, per the standing Figma rules.

## Decisions for Kevin

1. Name and placement: page called "TUI" in the same file, as directed. Client name in product language: "Hutch in the terminal" is the working label; the plan assumes no separate brand.
2. Priority order if time is short: approvals and stream components first, overlays last. The plan builds in that order anyway.
3. Settled by Kevin, Dec 15, 2026: the TUI is not standalone. It is another client on the same daemon channel as the desktop (runs, approvals, receipts as they already exist), offered for users who want the lower CPU cost of a terminal instead of the full GUI app. That motivation is a design driver: the surface should look and feel light, no animation-dependent states, nothing that implies heavy rendering.

## Out of scope for this plan

No code, no new slice card yet. Once the design is approved and built, a TUI client slice can be minted into BUILD-PLAN as its own track, with its own lane decision.

## Build log, round 8 (Dec 15, 2026, Kevin's review round)

Kevin reviewed the set and asked for six things; all six are in the file.

- Extensive review: every screen read from its render. Fixes: per-screen header sub-lines on screens 16 to 23 (they had kept the job-chat default); the last bracketed key actions converted to chips (standing rules revoke, spend overlay edit, private close, run list actions); the private warning frame is dashed now, per the Dec 11 decision; a Feed card that named bare keys in prose was reworded; Screen 08's mini status line confirmed as designed, not missing.
- Composer selection: it had not been designed. Now three states (default, focused, live) as components, focused placed on the main chat and the start screen. Full spec in TUI-KEYBOARD-AND-INTERACTION.md.
- Sidebar: rebuilt against OpenCode's session sidebar (context, connections, tasks) and Hutch's own desktop nav. New shape: New chat and Private chat actions with their key chips, GO TO with a waiting badge on Activity, BOTS, CHATS, a THIS CHAT section (model and provider, context bar, today's spend), then posture, Settings and daemon state at the foot.
- Provider setup: Screen 24 (connected provider with per-bot keys and limits, add-a-provider list with the subscription route honestly marked as needing a daemon route, and the four-step add flow). There was no such page before; the first-run screen only pointed at the idea.
- Compact chat: Screen 25 plus the TUI/ToolCallGroup component. Folding rules in the keyboard doc: finished steps fold as the next starts, a finished run folds to one line, failed and parked steps never fold.
- Bot faces: a Bot faces sheet (main mark in five states, eight residents as glyph faces, placement rules) and a glyph face on the bot card. One identity record per bot (resident plus identity colour, set in the bot's settings); the app draws the vector, the TUI draws the glyphs; state lives in the eyes in both. Faces sit beside the card content on roster cards (an earlier build stacked the face on top, grew the cards and overflowed the roster; the beside layout and fresh instances fixed it, verified in the render). Honest limit found in review: box-drawing outlines are hairline in Geist Mono, so faces were set at 18px; the eyes carry the state, the outline carries the silhouette.
- Performance mode: Settings card on Screen 19, a fourth OFF panel on the Motion frame, and the spec in both docs. Fewest redraws: no pulse, chunked streaming, paged history, compact density with it.
- Arrangement: the page is now laid out by sections and flows with labels: Reference; Section 1 Start and setup; Section 2 Everyday chat; Section 3 Work and approvals; Section 4 The colony and around it; Section 5 Spec; components library at the far right. Final audit: 36 top-level frames, zero overflow, zero overlap. The audit was re-run after the bot faces fix landed on Screen 11 (the first re-run attempt hit Figma 503s): 42 top-level nodes (36 frames, 6 section labels), 966 nodes checked, zero overflow, zero top-level overlap; the only sibling overlaps are the designed dim-plus-overlay layers on Screens 05 and 09.

## Build log, round 9 (Dec 15, 2026, the cell logo)

- Kevin decided in the main chat: the start and first-run screens carry the cell rendition of the Visor mark, not the vector Lockup, because a terminal cannot render the Lockup under the Geist Mono, text-only rule. Applied from the approved proposal (workspace/proactivity/hutch-tui-cell-logo/).
- New component TUI/CellLogo (492:6294) in the components library: the mark as seven lines of half-block characters in Geist Mono at 30px, fill bound to the primary colour variable so all theme modes carry it, over a mono wordmark ("hutch" in text-primary, the period in primary). Screens 14 and 15 now instance it (Screen 14 at full size, Screen 15 scaled to 0.62); the vector Lockup instances are removed from both screens.
- Brand reference: the Foundations frame gains a Brand reference row holding a small instance of the real Lockup (16:19) with the note that the terminal renders the cell rendition and the cell mark is never a replacement logo.
- Geometry note for the next builder: block glyphs advance a full em in Geist Mono (a space advances 0.6em), so the mark's natural width at 30px is 498px, not the 276px a uniform cell grid suggests; the mark text is fixed-size (textAutoResize NONE) so instances hold their bounds. A real terminal grid is uniform, so the client renders the mark at true cell width; the Figma rendition is proportionally wider, which is a font-metric difference, not a drawing change.
- Audit after the change: 51 top-level nodes, zero top-level overlaps (the Foundations frame grew for the brand row and the Themes frame moved down to clear it), zero out-of-bounds or overlapping children inside Screens 14 and 15, Foundations, and the new component. Screenshots re-shot: screen-14-start.png, screen-15-firstrun.png, foundations.png.
- Component sweep (same round, Kevin's addition from the main chat): the whole 08 TUI page was scanned for Lockup or Mark instances and for wordmark texts. The only vector Lockup on the page is the Foundations brand reference, kept untouched. No component (StatusBar, Sidebar, ConversationHeader, BotCard, or any other of the library's components) carries a logo, lockup instance, or wordmark slot: the roster and bot marks are resident glyph faces, which are bot identity, not the Hutch logo, and the Bot faces sheet already draws the main mark as glyphs. So no component swaps were needed; every logo slot on the page is in its correct form (cell mark on Screens 14 and 15, brand reference on Foundations, no logo slot elsewhere). The components library audit shows TUI/CellLogo clean; the only flags in the library are pre-existing and unrelated to the logo work (the BotFace IdentityDot sits over the glyphs by design, and one SettingsTabs bounds item from an earlier round).
- Redo (same day, Kevin's call): the first build drew the mark as half-block text, and in Figma that does not tile: the font's line metrics gap the rows, so the mark rendered as separated stripes instead of the solid Visor. Kevin flagged it, and the mark was rebuilt as a true cell grid: the proposal's drawing converted to a 17 by 14 pixel grid (each half-block character becomes two pixel rows), drawn as rectangles bound to the primary variable. That is also what a terminal grid actually produces, so the Figma component and the client now agree. The earlier geometry note in this log (498px text width) is superseded: it described the failed text build.
- TUI-exclusive wordmark (same day, Kevin's direction): the wordmark is no longer set as plain mono text. "hutch." is drawn on a half-size cell grid inside the same component (letters 5 by 7 cells in the text-primary role, the period as a primary block at the baseline), because the brand font cannot render in a terminal and plain typed text is not a wordmark. Component TUI/CellLogo is now 340 by 366: cell mark, then the cell wordmark. Final audit after both fixes: zero out-of-bounds or overlapping children in Screens 14 and 15 and the component, zero top-level overlaps on the page, both screen instances still linked to the component. Fresh screenshots: screen-14-start-v3.png, screen-15-firstrun-v3.png, cell-logo-component-v2.png.
- Round 10, feed reconciliation (Dec 15, 2026, Kevin's catch): the TUI feed still showed the Dec 11 feed definition (a generic card stream) while the GUI feed had been redesigned in the file (Desktop 18, 18b, 18c, 18e, 18f plus the feed spec frame). Screen 04 was rebuilt to the GUI's feed in TUI form: instructions bar with the looked-at meta line, a NEEDS YOU card with its job state box, NEW FOR YOU offer cards with fact rows and Discuss / Let's do it, and the rail (WHAT HUTCH LOOKS FOR, SCHEDULE AND SPEND, STOPPED SHOWING). Two new screens beside it: Screen 33 (why this and working: the reason panel replacing the rail with the four facts, and the offer card in its working state with the step bar) and Screen 34 (first run: tell Hutch what to look for, the input bar, four starter chips, the daily ceiling). Section 05 and everything below it shifted down one row to make room. The GUI's MORE FROM THIS LOOK finds sit on Screen 33's earlier draft and were removed from it to match 18c (the reason panel replaces the rail); they remain a stream section below the fold of Screen 04's scroll, not a rail panel. Audit after the rebuild: zero out-of-bounds or overlapping children in Screens 04, 33 and 34, zero top-level overlaps on the page, full-frame screenshots read before reporting (screen-04-feed-v2.png, screen-33-feed-why-v2.png, screen-34-feed-first-v1.png). One build lesson: frames created by script keep their 100px creation height until both axis sizing modes are set to hug, and a FILL spacer in a row will stretch the row to that height; rows that need spread use SPACE_BETWEEN groups, never spacers.
- Scrolling spec (Dec 15, 2026, Kevin's question): the keyboard doc had block navigation (j / k, g / shift+g) and the wheel, but no page keys and no follow rule. Added to TUI-KEYBOARD-AND-INTERACTION.md: a Scrolling section (pgup / pgdn page by blocks with overlap, the follow rule with the status bar's "new below" count, line scrolling inside a taller-than-screen block, the same paging in overlay lists) and a Feed key table (e, d, l, i, x, r, m in the feed context). The updated doc was pushed to the repo at docs/tui/ the same day.
- Audit round 11 (Dec 16, 2026, code/Figma reconciliation): full-page audit found one nested bounds issue on TUI/SettingsTabs (Tabs frame 36px tall in a 34px component with strokes included in layout, 1.5px overflow top). Fixed in the Figma component by setting height 36 and excluding the border stroke from layout; component and all five instances now contain the tab row cleanly (9297 parent/child checks, zero nested out-of-bounds, zero top-level overflow or overlap). Code follow-up added the open-chat tab strip (session tabs), fixed-bottom adaptive composer with min/max columns and cursor-visible tail scrolling, composer cursor editing, transcript scrolling without losing composer focus, private inner-line scrolling, and the clean-up of fixture wording in runtime strings; keyboard and scrolling docs updated to match. Figma additions same day: new component TUI/SessionTabs (603:6649) in the components library (770 by 20, bound to selection/panel/ground/text variables, showing active Main chat, pending/working marker, idle chats and a 2› overflow count); new Screen 35 (603:6661, cloned from Screen 01, tab strip inserted as the first auto-layout row and transcript frame reduced 276 to 244 so the 40-row frame holds all content at 16 to 744); new SectionHeader/07 (603:6856) and a companion spec card (603:6861) covering tab keys, composer minimum/maximum/height cap, tail cursor window and scrolling rules. Final Figma audit: 56 top-level nodes, 0 nested out-of-bounds, 0 top-level overlaps, 0 small/clipped text boxes.
