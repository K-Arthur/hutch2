# Coding workspace / Coding Agent Mode — design handoff

Date: 2026-12-28
Design file: [Hutch — Design Foundation](https://www.figma.com/design/lqUxHTLyVIWyqEMw2Fwo1G/Hutch-%E2%80%94-Design-Foundation?node-id=409-24457)
Section: **`02 Desktop app` → `AO · Coding workspace — entry, workspace, engines, plan, changes, run, review and states`** (`1132:70588`)
Status: design complete in Figma; implemented in the desktop shell and daemon on
2026-12-29 (see `docs/coding-workspace.md`).
Architecture basis: `docs/adr/0003-coding-workspace.md` (ACP control plane, separate
engine/provider/model, tool-time policy, workspace registry, worktrees, durable sessions).

The Figma section is the source of truth for layout, copy, states and prototype wiring.

## 1. What was designed

A focused coding mode inside the existing Hutch desktop shell, reusing the design system
rather than a competing code-editor theme:

- **Entry and navigation:** `Code` is a first-class item in `Sidebar v2` (expanded and
  collapsed; added to the shared component, existing screens retain overflow-safe layout).
  The Code hub (`Desktop / 62`) lists registered workspaces, engines and recent sessions.
- **Workspace and trust:** pick a folder, see Git/branch/snapshot state, create a worktree
  and decide explicit per-workspace repository trust before `.opencode`/`.commandcode`
  config, hooks or MCP can load.
- **Engine separate from model:** OpenCode and Command Code are coding engines, not C4
  providers. Engine picker, provider/model route, model source, Plan/Build mode and
  reasoning effort are separate choices (`Desktop / 63`, `Desktop / 72`).
- **Conversation and composer:** a working session with engine/model/mode/effort chips,
  context chips, ask-first posture, Queue/Stop and a persistent composer across panel tabs.
- **Plan and progress:** Plan mode edits nothing; a proposed plan uses Step rows and
  Start build switches to Build. The right rail carries plan progress and session facts.
- **Changes and review:** file list with change glyphs (`+`, `~`, `−`) and counts, inline
  diffs with old/new line numbers, a conflict guard for outside edits, a Reviewer comment
  with a suggested fix, and a separate commit approval.
- **Execution:** command output as selectable terminal text, repo checks as Passed / Failed /
  Running / Skipped rows, and the bounded `.hutch/checks.json` gate (2 fix attempts).
  Commands are transcript output plus configured checks; no free-form PTY is drawn because
  the daemon has no terminal service.
- **Approval:** a docked `Code / Permission request` explains the command, action class,
  cwd, risk, expiry and what stays out of bounds; delete is one-time only; inbox screens
  56–60 are reused.
- **Delegation:** subagent tasks in separate worktrees (Explore / Reviewer), one prompt per
  session, concurrency and process-pool limits.
- **Sessions and workspaces:** filter, resume, cancel, transcript and engine-process state.
- **States and accessibility:** loading, empty, engine unavailable, sign-in failed, offline
  and permission denied; focus order, key map, announcements, status shape + word, focus
  ring, targets, contrast; plus a 1024 × 768 tablet sheet layout and a flow/mapping board.

## 2. Screen and spec inventory

All desktop screens are `1440 × 900` dark by default (all paints bound to `color` variables,
so Light and other themes follow variable modes). Every screen has a `SPEC · …` strip
beneath it with PURPOSE / COMPONENTS / STATES & DATA / ACCESSIBILITY.

| Screen | Figma node | Spec node | Covers |
| --- | --- | --- | --- |
| Section label — AO | `1132:70589` | — | Purpose and section contract |
| Coding workspace / components | `1132:70593` | — | 11 reusable coding components + usage notes |
| Desktop / 62 Coding workspace start | `1136:72674` | `1150:78791` | Entry, workspaces (selected, needs trust, no Git), engines, recent sessions, policy summary |
| Desktop / 63 New coding session | `1136:73039` | `1150:78806` | Worktree/branch, engine choice, model source/model/mode/effort, project trust, session permissions |
| Desktop / 64 Coding workspace working | `1133:98157` | `1150:78821` | Live conversation, tool calls, turn status, plan progress, composer controls |
| Desktop / 65 Plan mode | `1137:76230` | `1150:78836` | Proposed plan card, Start build / Edit plan / Ask for changes, zero edits, build preview |
| Desktop / 66 Changes and diffs | `1137:76657` | `1150:78851` | File navigation, hunk/context/add/remove diff lines, conflict guard, revert/review |
| Desktop / 67 Execution and checks | `1138:74160` | `1150:78866` | Command output, terminal block, check rows, fix gate, command list |
| Desktop / 68 Code review and commit | `1138:74536` | `1150:78881` | Reviewer comment, suggested fix, apply/dismiss, review summary, commit approval note |
| Desktop / 69 Permission request | `1140:76449` | `1150:78896` | Docked destructive command request, policy reason, bounds, next-step copy |
| Desktop / 70 Delegation and parallel tasks | `1140:76860` | `1150:78911` | Delegation rows, task cards, worktree/branch isolation, pool limits |
| Desktop / 71 Sessions and workspaces | `1143:77012` | `1150:78926` | Filters, session history (working/needs you/failed/done/cancelled), resume/cancel, process pool |
| Desktop / 72 Coding engines | `1143:77383` | `1150:78941` | OpenCode ready, Command Code sign-in needed, plan key vs external login, ZDR, trust, defaults, diagnostics |
| Desktop / 73 Coding workspace states | `1143:77722` | `1150:78956` | Loading, empty, engine unavailable, sign-in failed, offline, policy denied with one recovery each |
| Desktop / 74 Accessibility | `1149:78403` | `1150:78971` | Focus order, keys, announcements, status shapes, focus ring, targets, contrast |
| Tablet / AO01 Coding workspace | `1149:78988` | `1150:78986` | 1024 × 768: Sidebar collapsed, conversation first, Changes sheet over scrim |
| Coding workspace — interaction flow | `1149:79231` | — | 9-step flow, backend C1/C3 mapping, implementation decisions, states map |

Start here index: `00 Start here` → `page/02 Desktop app` card `409:24472` now lists
`AO · Coding workspace` (`1155:2`), below the concurrent `AP · Email accounts and assistant`
entry.

## 3. Component inventory

Component library: `1132:70593` (`Coding workspace / components`, 1680 × 2180).

| Component | Node | Variants / properties | Notes |
| --- | --- | --- | --- |
| Code / Context chip | `1132:72348` | label, file icon, remove icon; hug | AGENTS.md / file / folder chips in composer |
| Code / Workspace row | `1132:72393` | `state=default`, `state=selected` | Folder tile, name, path, branch/session meta, nested Status/Inline, chevron, selected check; 80 high |
| Code / Session row | `1132:72428` | `state=default`, `state=selected` | Engine tile, title, workspace/branch/engine/time meta, nested status |
| Code / File change row | `1132:72438` | `state=default`, `state=selected` | Change mark (`+`/`~`/`−`), mono path, stats |
| Code / Composer | `1133:97903` | `idle`, `working`, `plan`, `blocked` | Chips, prompt, mode/engine/model/effort, ask-first posture, send/Queue/Stop |
| Code / Diff line | `1133:97926` | `context`, `add`, `remove`, `hunk` | Old/new line numbers, sign and code; added uses primary-wash, removed error-wash, signs carry meaning |
| Code / Check row | `1133:97968` | `passed`, `failed`, `running`, `skipped` | Nested Status/Inline + check name + mono detail; 50 high |
| Code / Command row | `1133:98000` | `done`, `running`, `failed` | Command summary + exit/duration + status |
| Code / Task card | `1133:98121` | `running`, `needs`, `done`, `failed`, `cancelled` | Owner, task, meta, status, progress bar, actions |
| Code / Engine row | `1133:98122` | single component, nested status | Engine tile, name, version/capability meta, status |
| Code / Permission request | `1133:98135` | single component, 720 wide | Waiting status, expiry, title, plain what, command block, tool/class/cwd, scope, Approve once/Deny/Why this stopped |

Reused design-system pieces: `Sidebar v2` (with new `Code` nav item in both expanded
`35:500` and collapsed `35:631` variants), `Button` (23:24 kind×size), `Icon button`
(806:33624), `Tab` (968:400), `Field / Select` (968:468), `Switch` (968:427), `Avatar`
(16:224), `Tool call` (969:484), `Delegation` (969:609), `Turn status` (969:662),
`Step` (1004:50127), `Context meter` (969:916), `Status/Inline` (926:2291/2294/2297/2300/2303),
`icon/*`, layout kit patterns (Card head 43 / radius 10 / surface-panel + line),
`type/*` Geist and Geist Mono styles, and `color`/`spacing`/`radius` variables.

## 4. Interaction flow and prototype wiring

Reference board: `Coding workspace — interaction flow, backend mapping and implementation
decisions` (`1149:79231`). The 9 steps are Entry → Workspace & trust → Engine & model →
Plan or Build → Delegate & parallel → Approve → Review changes → Run checks → Commit &
continue.

Figma prototype:
- **4 flow starting points** on `02 Desktop app`: `Coding workspace — entry to review`
  (`1136:72674`), `Coding workspace — permission request` (`1140:76449`),
  `Coding workspace — engines` (`1143:77383`), `Coding workspace — states` (`1143:77722`).
- **45 click-through links** wired with DISSOLVE / ease-out / 0.15 s: 62→63; 63 Cancel→62
  and Start session→64; plan Start build→64; panel tabs across 64–68 and 70; Sessions→71;
  66 Review all 3→68; 67 Ask Code to fix→69; 68 Back to changes→66 and Looks good→64;
  69 Approve once / Deny→64; 71 New session→63 and Open session→64; 73 recovery buttons→72
  or 63; Tablet Open review→68. `67 tab Checks 4` was skipped because its target is the
  same screen (self-navigation is not a valid prototype destination).

## 5. Design decisions for implementation

1. **Engine is not a provider/model.** Engine ids (`opencode`, `command_code`) never enter
   the C4 provider directory. Engine, provider and model are separate controls; model
   source is `hutch_router` / `engine_native` / `byok`. Proxy-routed cost is Hutch-computed;
   engine-native usage must be labelled computed or unverified.
2. **Plan and Build only.** Command Code `dont-ask` and `bypass` modes are not offered in
   Hutch UI. Plan mode edits nothing and runs no commands; Start build switches mode.
   Policy always evaluates every engine permission prompt.
3. **Tool-time policy, fail closed.** Unknown or ambiguous permission shapes, outside paths
   and symlink/redirection escapes are refused. Delete, pay, sign and new sends are
   one-time only and never rememberable. Approve once re-checks paths; approvals stay in
   `/v1/approvals` and the existing AN inbox.
4. **Project trust is explicit per workspace and recorded.** Repository `.opencode` /
   `.commandcode` agents, hooks and MCP stay off by default; ACP never grants folder trust
   itself. External Command Code login shares `~/.commandcode` and must warn before opt-in.
5. **Worktrees per session.** Branching is `git worktree add` via argv (no Git library);
   outside edits block overwrite via the conflict guard; commit and push are manual and
   approval-gated; nothing is pushed from the workspace.
6. **Execution is transcript + checks, not a PTY.** Command output is the engine shell
   tool's recorded output; the check gate reads `.hutch/checks.json`, caps fix attempts at
   two, then stops and asks. A free-form terminal should not be implied until a daemon
   terminal service exists.
7. **One transcript store.** Session status, plan step state, files changed, checks, cost
   and counts are computed from the transcript store, never cached separately in the UI.
   `session/load` replay updates are filtered; cancel sends `session/cancel` and ends on
   the prompt response.
8. **C1/C3 additive mapping.** `GET /v1/coding/engines`; `POST/GET /v1/coding/workspaces`
   plus worktree routes; `POST/GET /v1/coding/sessions` and `GET /v1/coding/sessions/{id}`;
   `POST /v1/coding/sessions/{id}/messages` (creates run, returns run id);
   `GET /v1/coding/sessions/{id}/events` (or reuse run stream);
   `POST /v1/coding/sessions/{id}/cancel` (or existing run cancel); approvals reuse
   `/v1/approvals*`; `/v1/coding/runs` stays compatible. Run fields: `engine`,
   `engine_session_id`, `workspace_id`, `worktree`, `model_source`, `provider`, `model`,
   `mode`. Events reuse C3: `run.started`, `tool.proposed`, `tool.executed`,
   `approval.requested`, `approval.decided`, `budget.tick`, `run.ended`.
9. **Status and colour rules.** Every state is shape + word (`Status/Inline`); amber means
   a person must act (conflict guard, needs you, permission); rose means failure; added
   diff lines also carry `+`, removed carry `−`; focus is only for keyboard focus with a
   3 px ring. No colour-only meaning.
10. **Responsive tablet.** At 1024 × 768 the global sidebar folds to the 64 px rail,
    conversation stays primary and changes open as a right sheet with scrim, title, close
    button and focus return to Changes 3.

## 6. Validation and evidence

Scripted review over the finished AO section: **0 text-style/paint-binding violations,
0 spacing/radius scale violations, 0 clipped/overflowing content children, 0 sibling
overlaps in desktop content, 0 text-text overlaps, 0 image fills, 0 screens with more than
one primary button** (component library masters excluded from the primary check).
All desktop/tablet screens and the flow board use `type/*` text styles and bound `color`
variables. Reused system components are instances, not detached copies.

Visual review evidence (PNG renders from Figma):
`.agent/figma-evidence/final/` — `s62.png` … `s74.png`, `tablet.png`, `flow.png`,
`components.png`, `start.png`, plus contact sheets `sheet1.png` and `sheet2.png`.
Notes from visual review: fixed state-card button clipping, engine-settings footnote
collision, duplicate task-card Stop action, check-row wrapping, accessibility text wrap,
status nested-size clipping and flow-column width; all final screens re-checked.
