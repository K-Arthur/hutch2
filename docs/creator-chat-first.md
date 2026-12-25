# Creator, chat first

Status: plan, partly built, 2026-12-24. Supersedes the build order of Creator
Upgrade D. It does not remove any Studio surface; it changes which surface is
the front door.

Design: Figma file "Hutch, Design Foundation", page 02 Desktop app, section N
(frames N1 to N6, N3b) and page 08 TUI, frame T45. Voice is N4, built on the
real Voice mode screen 24d, so the two cannot drift apart.

## Why this exists

Upgrade D designed a capable editor: edit plan card, delivery check, frame
inspector, NLE export, style profile. Review feedback: it works like an editor
with many things to learn, and the goal is the opposite. Grok, Claude and Meta
Muse let people say what they want and review a result. Hutch should do that
for the user's own footage, and it should keep working while the user is away.

What is wrong, concretely:

1. The front door is a screen (Video studio), not a sentence.
2. The approval is for a plan written in editor words (takes, cuts, B-roll
   slots, chapters). People approve machinery, not an outcome.
3. QC, NLE export, style and hard-no are first-class UI. They are agent
   behaviour and should be reachable, not required.
4. The user is expected to watch progress bars. Nothing is built around
   leaving and being called back.
5. Nothing ships for the agent side: no default assistant, no creator skill, no
   MCP preset. Result quality is left to whichever model the user picked.

## What already exists (verified in this tree, 2026-12-24)

| Need | Already in the daemon | Gap |
| --- | --- | --- |
| Assistants | `bots/`: name, face, job description, persona, tools, workspace, schedule, event triggers (file, email, webhook, url) | Built in this slice: `ready_made/` adds Studio and Planner. |
| Skills | `skills/`: SKILL.md plus scripts, per-assistant via `skill.<id>`, user accepts a digest once (gate) | Built in this slice: four creator skills ship inside the daemon. |
| MCP | `mcp/`: stdio servers, tool allowlist, per-tool action class and price | No creator presets. |
| Tools for the model | `media_*`, `edit_plan_*`, `cut_and_render`, `media_nle_export`, `delivery_check`, `style_*`, `studio_*` | Built in this slice: the agent tool bridge (see "Agent tool bridge" below). An assistant is offered only the Hutch tools its allowed skills name, each call goes through the policy gate with its full arguments, and the daemon token never reaches the agent. |
| Voice | `voice/`: a session carries a `bot_id` and starts runs | No creator hand-off, no spoken confirmations. |
| Approvals | `policy/`, approval inbox, phone push with signed decisions (`push/`) | Push only knows approvals. No "draft ready" or "blocked" notice. |
| Background | Job chats, hand-off, cron schedule, file trigger | Not wired to the creator pipeline. |
| Desktop OS notification | Removed in S3.1b with `tauri-plugin-notifications` | Open decision, see below. |

## The model: ask, leave, decide

1. **Ask.** One sentence by text or voice, plus a clip (drop, attach, or a
   watched folder). "Make this a 30 second Short for TikTok, my usual style."
2. **Leave.** The default video assistant runs as a job. It shows as a dot in
   the sidebar and a row in Activity. The user does something else.
3. **Decide.** The user is asked at three moments only:
   - the draft is ready (answers: Looks good, Change something, Stop),
   - something costs money or posts anywhere,
   - a hard-no rule blocks the plan, or the request is ambiguous.
4. **Go deeper only if wanted.** "Open in Studio" shows the plan, timeline,
   delivery check, frame inspector and NLE export. Nothing is lost.

The card the user sees leads with the result: the 480p draft, three plain
sentences about what changed, one line of checks. The plan numbers sit behind
"Show what I did".

## Reconciling this with the approval gate

The daemon requires an approved EditPlan before `cut_and_render`, and before a
final render when plans exist. The model can call `edit_plan_approve`, so the
user is in the loop only if policy makes that call ask. We keep the gate and
reuse Hutch's own approval vocabulary instead of adding a setting:

- The first plan asks, in plain words: **Allow once**, **Always allow…**,
  **Deny**. This is the card Hutch already uses in Activity and docked in chat.
- **Always allow…** on a draft render is how "drafts on their own" is chosen.
  It writes a standing rule through the existing policy path, recorded as
  `decided_by: standing_rule:<id>`. Nothing is approved silently in a client.
- The assistant never offers or switches this by itself more than once, and
  never for a class the user has not seen. The rule list is shown on the
  assistant's page, with a way to remove each rule.
- Posting is `Send`, generated B-roll is `Pay`. Neither is covered unless the
  user writes a rule for that exact class.
- After a draft exists, the question changes from "approve this plan?" to
  "Is this the one?": **Looks good** makes the final, **Change…** goes back to
  chat, **Stop** ends it. Looks good is what records the plan approval for the
  final render.
- If policy cannot express "draft renders only", or the daemon cannot render a
  draft before the plan is approved, that is a daemon change. It is named in
  the PR and not worked around in a client.

## Default assistants and skills

Two ready-made assistants, listed under "Or start from a ready-made one" in
the Add an assistant dialog (Figma N5a), next to describing one in a chat or
setting one up step by step. Adding one writes its skills and the assistant and
allows nothing: each skill is then read by the person, one at a time, in the
first-use review (N5c), and allowed with "Allow this skill" or left for later.

Built (daemon `ready_made/`, routes `GET /v1/ready-made` and
`POST /v1/ready-made/{id}/add`; desktop Tauri commands `ready_made_list` and
`ready_made_add`; no new dependency):

- **Studio, the video editor.** Face `triangle` (orange). Skills:
  `creator-edit-video`, `creator-qc-and-fix`, `creator-platform-specs`.
- **Planner, the content planner.** Face `pebble` (purple). Skills:
  `creator-content-plan`, `creator-platform-specs`.

Each assistant's tool list is `skill.<id>` entries only, and the assistant works
in the workspace the person chose in setup. Without one, adding fails with
`workspace_not_set` and nothing is written. A skill folder that already exists
is never overwritten, and a failed add removes the folders it wrote.

Each skill names the tools it expects in `allowed-tools` (all verified to exist
in `/v1/media/tools` and `/v1/studio/tools` by a test). None names
`studio_item_publish`, `_submit`, `_schedule` or `_approve`: those stay the
person's. Each skill also tells the model to say so and stop if none of the
named tools are offered in the run, so an assistant never describes edits it
cannot make. That sentence still matters: an assistant whose skills are not yet
allowed, or whose bot has no grants, is offered nothing.

Not built: Studio's file trigger on a raw-clips folder and Planner's Monday
schedule. Both are optional and off.

Skills are the answer to "different models give different results":

1. **A fixed skill** per task: order of tools, stop conditions, what to tell
   the user, what is never done (never post, never spend unasked).
2. **Platform facts as data**, not model memory: lengths, aspect, safe zones,
   caption norms, read from the daemon.
3. **A self-check loop**: run the delivery check, fix blocking findings, at
   most two rounds, then report or ask.
4. **Fewer tools for small models.** One composite tool runs the deterministic
   part (preflight, match, plan, draft, check, fix loop) as a daemon job. The
   model supplies the brief and relays results. This is also what makes it a
   true background job.
5. **Evals per model.** A small golden set (clip plus script plus expected
   gates). Score: right gates asked, delivery check passes, nothing posted.
   Show the result next to the model in the picker.

Shipped skills still pass the existing digest gate. The user reads the skill
once and allows it before an assistant can use it. Re-reading is asked again if
the file's digest changes.

## MCP

Principle: fewer tools, safer tools.

- **Core stays built in.** FFmpeg editing, planning, QC and NLE export are our
  typed, gated, tested tools. We do not swap them for a general FFmpeg MCP
  (the public ones list 80 or more tools, which makes small models worse).
- **Optional presets, off by default**, each with an allowlist, action classes
  and prices already set, keys in the keychain:
  - publishing and scheduling: hosted wrappers such as QPost, Upload-Post,
    PostEverywhere, Planoly, Socialync (existence confirmed by directory
    listings on 2026-12-24; security, pricing and platform limits not
    reviewed). Every publish tool is class `Send`: always asks.
  - hand-off to a desktop editor: a DaVinci Resolve MCP exists. We already
    export FCPXML, Premiere XML and OTIO, so this is not needed in v1.
  - voice-over, stock footage, calendar, notes: to be verified one by one
    before a preset ships. None are claimed here.
- Hutch's own direct YouTube, Instagram and TikTok connections (Phase 3) stay
  the default way to queue a verified draft.

## Notifications and background

Hutch's rule stands here too: **a notification can never approve anything**
(desktop screen 47). It opens the chat. Phone approvals are the separate signed
Face ID path that already exists.

| Moment | Where it shows | Needs |
| --- | --- | --- |
| Needs you (plan or draft) | In-chat card, Activity "Needs you", sidebar dot, desktop alert that opens the chat, phone push (exists for approvals) | Card reuse only |
| Draft ready, finished, blocked | In-chat card, Activity, sidebar dot, toast, TUI status bar and bell | New notice kind in `push/notice.rs` for the phone |
| Desktop OS alert | Designed (screen 47), not built: the plugin was removed in S3.1b | Open decision |

Open decision, desktop OS alerts. Options: (a) first-party Tauri command that
calls `notify-send`, `osascript` or PowerShell, no new dependency; (b) the web
`Notification` API in the webview, if WebKitGTK allows it; (c) a plugin, which
needs a dependency entry and a reason for the S3.1b removal not to repeat. The
build recommendation is (a). Nothing here blocks Phase 1.

Privacy: a notice carries the assistant name, a verb and a short title. Never
the script, the transcript, file paths or private-run content.

## Voice

Hutch's rule stands: **voice never approves** (desktop screen 24). Voice can
ask, change, stop and read results. Every approval is a click, a key, or Face
ID on the paired phone.

- "Make a Short from the clip I just dropped" starts a Studio run through the
  existing voice session (`bot_id`). Studio answers in one spoken sentence and
  keeps working.
- "Make it shorter" and "stop" are accepted by voice. "Looks good" is not an
  approval; the card says "Voice can't approve" and waits.
- Transcripts follow the normal chat store. Nothing about voice is cached
  separately.

## Terminal

- `/studio <ask>` or just typing in the Studio chat. Status bar shows the job.
- The existing waiting panel is the decision card. Keys are letters, Enter
  never approves.
- Studio panes 4 to 6 stay as the depth view.

## Build order

Phase 0, this plan and the Figma frames in section N (Desktop) and Terminal
frame T45. Done before any code.

Phase 1, corrected after checking the code. The earlier draft said "no daemon
change". That was wrong: an assistant cannot call the media or studio tools
(see the table above), so a Studio assistant cannot yet do the work its skills
describe.

Done in this slice:
- Agent tool bridge, tested and checked live against the real ZeroClaw 0.9.0
  (next section).
- Daemon `ready_made/`: Studio and Planner templates, the four creator skills,
  list and add routes, tests (8 integration, 3 unit).
- Desktop: Studio and Planner in the ready-made list, and the first-use skill
  review after adding. Keyboard: focus lands on Allow, Escape means Not now.

Still to do in Phase 1:
- Result card in chat (draft video, three sentences, one line of checks). It
  can be driven now by the deterministic client pipeline already used by the
  Video studio (`edit-plans/{id}/approve|revise|cut-and-render`), with Looks
  good, Change and Stop, without waiting for the bridge.
- "Always allow…" on the plan card, through the existing policy path. If it
  cannot express draft renders only, Phase 1 ships Allow once and Deny only,
  and the daemon change moves to Phase 2.
- Terminal: the same card as a waiting panel, `/studio`.

Phase 2, daemon:
- Composite creator job with the bounded fix loop and job events.
- Notice kind for draft ready, finished and blocked. Desktop OS alert decision.
- Evals and the per-model result in the picker.

Phase 3:
- Voice hand-off and spoken updates. Watch-folder onboarding. Planner's
  weekly schedule. Phone card for the draft.

Upgrade D depth view, built 2026-12-24 (not yet the chat-first cards):
- Desktop: edit plan card, delivery check with frame inspector, NLE export
  menu, queue-drafts step and Settings > Video editor (style profile, hard-no
  rules, reference videos, 480p-first, renders at once). Checked live in a real
  browser against a real daemon, start to queued drafts.
- Terminal: panes 4 to 6 (Plan, Check, Style), `/plan`, `/check`, `/nle`,
  `/hardno` and four palette entries. Checked in a real terminal against a real
  daemon with the real media engine: plan, approve a 480p draft, render,
  automatic delivery check, finding decision, OTIO export, three queued drafts,
  a hard-no rule saved and confirmed, zero requests while idle.
- "Renders at once" now writes `max_jobs` in the media config. The daemon reads
  it once at start, so it applies the next time Hutch starts, and the settings
  tab says so.

Still to do after this: the in-chat plan and result cards, Activity and sidebar
job rows, OS alerts, the composite job, the phone notice and voice hand-off.
The depth view reuses the same cards, so nothing designed so far is thrown away.

## Agent tool bridge (built, 2026-12-24)

The owner's decision was "let it work however is most optimal". What was built:

- ZeroClaw has a first-class MCP client. Hutch renders one `[[mcp.servers]]`
  entry named `hutch` into the ZeroClaw config, a stdio server that runs
  `hutch-daemon agent-bridge`, and puts it in the default agent's bundle. No new
  dependency, and no change to ZeroClaw.
- `agent-bridge` is a thin relay. It forwards each JSON-RPC line to the daemon
  route `POST /v1/agent-bridge/rpc` and holds no daemon token. The daemon token
  does not open that route (401), and neither does a missing or made-up
  credential.
- Credentials are per run. ZeroClaw starts with a bootstrap token in its process
  environment only (never in `config.toml`, a log, the transcript or a stub
  model's request). While Hutch opens a ZeroClaw session it opens one slot for
  that run; the relay claims it once and gets a session token bound to that
  run, that assistant and its tool list. The token dies when the run ends or
  after six hours.
- What an assistant is offered: the tools its **allowed** skills declare, in
  the media and Studio catalogs, that its own tool list grants as
  `hutch.<tool>`. Adding Studio or Planner grants those for the shipped skills.
  A skill the person has not allowed contributes nothing.
- Never offered, to anyone: `edit_plan_approve`, `studio_item_approve`,
  `_submit`, `_schedule`, `_reschedule`, `_publish`, `studio_plan_delete`,
  `studio_workflow_run`, the account tools and the videogen draft and promote
  tools. Tools of class `send` or `pay` are never offered either. The shipped
  `creator-edit-video` skill no longer lists `edit_plan_approve`.
- Every call goes through the same policy gate as any other action, with the
  full arguments, as `hutch.<tool>`. Reads inside the workspace are allowed. Any
  write, render or plan change parks for the person's approval (or a standing
  rule they chose). The transcript has exactly one `tool.proposed`,
  `policy.decision` and `tool.executed` per call, with the receipt. The
  agent's own report of the same call is not stored a second time.
- ZeroClaw asks the client for permission before each MCP call but only sends
  the tool name and a truncated summary. So that step only checks that the run
  was offered the tool; the real decision is made by the daemon with the full
  arguments, and the person is asked once.

Checked live with the real engine and a stand-in model: a Studio run was shown
exactly its nine tools; a read ran and was recorded once; a write parked, did
nothing until approved, then ran; a person-only tool produced no event at all.

Known limits: runs are serialised (one session slot at a time), so a second
session waits up to 30 s for the first to open; a relay restarted by ZeroClaw
mid-session cannot reclaim its slot and fails closed; a call that waits for an
approval is capped by `tool_timeout_secs` (900) in the rendered config.

## What stays true

- Nothing posts without the user. Nothing spends unasked.
- Drafts are 480p and local until the user says final.
- Every count, cost and status is computed from the store, never cached.
- Keys live in the keychain. No notice carries content.
- The daemon does not yet read `generation.draft_first` or `max_parallel_jobs`
  from the style profile. Those are client-side until a daemon slice lands.

## Not verified yet

- Whether policy standing rules can scope to "draft renders only".
- Any run of Studio or Planner with a real hosted model. The bridge was checked
  with a stand-in model that asks for a named tool; whether a given real model
  follows the skills well is what the evals are for.
- Whether WebKitGTK shows web notifications in the Tauri shell.
- Security and maintenance of every third-party MCP named above.
- How any model scores on the golden set. The set does not exist yet.
