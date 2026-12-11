# Hutch Build Plan: Feature Breakdown, Order and Parallel Lanes

Companion to `HUTCH-REBOOT-PLAN.md` (the strategy). This document is the build order: every feature broken into session-sized slices, what each slice must produce, what it depends on, which lane it runs in, and the rules that keep agent-built code from rotting. Written December 11, 2026.

**Where the work happens:** on Kevin's PC, in his local repo, with his local agents (Claude Code primary, Antigravity Pro for parallel lanes, OpenCode as a lane and as Hutch's coding backend). Muse's role is coordination, briefs, review and this board. Nothing in this document authorizes a merge; Kevin merges.

---

## 1. How a slice works (read this before building anything)

A slice is the largest unit one agent can finish, test and hand over in one session, and the smallest unit worth reviewing. Every slice card in this plan carries the same six fields:

- **Builds:** the one thing this slice produces.
- **Done when:** the checkable end state. Not "works", but the specific test, screen or behaviour that proves it.
- **Depends on:** slices that must be merged first.
- **Lane:** which parallel lane owns it (section 8). Slices in different lanes may run at the same time only when their write sets do not overlap.
- **Write set:** the folders and files the slice may touch. Touching anything outside it means stop and re-brief.
- **Size guide:** S (under 2 hours), M (half a day), L (a full day). Nothing is XL: if a slice feels XL, it gets split before anyone starts it.

**Session protocol (every local agent session, no exceptions):**

1. Read this plan's slice card, the repo's `AGENTS.md`, and the slice's acceptance list. Then state back, in the session, what you are building and what you are not touching.
2. Check freshness: local HEAD versus remote HEAD, both recorded in the session's first message. Never build on a stale tree.
3. Work on a branch named `agent/<slice-id>-<slug>`. One slice, one branch, one pull request.
4. Write the failing test or the reproduction first where the slice changes behaviour. Contracts before implementations (section 2).
5. Run the local checks (section 9) and paste the receipt into the pull request.
6. The builder never merges and never reviews its own work. A different session (or Kevin) reviews against the slice card, then Kevin merges.
7. End the session with a handoff note in the PR: what was built, what was verified, what is left, any surprise. The next session starts from the note, not from memory.

**Why this document is an order, not a prompt library:** a prompt written today names files, PRs and schemas that will have moved by the time it is used, and a stale prompt confidently followed is worse than no prompt. So slices here are defined by outcome, contract and done check, which stay true as the tree moves. The actual prompt for a slice is written fresh at the moment the slice is claimed, by whoever dispatches it (the Hutch Rebuild chat or Kevin), from three live inputs: the slice card, the current tree state after the freshness check, and the previous slice's handoff note. Stockpiled prompts are a defect; if one is found lying around, it gets regenerated before use, never trusted.

**Hard limits that apply to every slice (the anti-mess rules, enforced by checks in section 9):**

- No file over 400 lines without a note in the PR explaining why; no function over 60 lines; no module with more than one reason to change. A "god" anything (god function, god component, god service) is a review rejection, not a style note.
- No new dependency without naming it in the PR and saying what it replaces. The dependency list is part of the product's footprint budget.
- No silent fallbacks, no swallowed errors, no TODO left in merged code. Unfinished work lives on the board, not in comments.
- State changes go through the policy layer. UI code never calls a provider, a tool or the daemon's internals directly; it calls the client API.
- Every user-visible string of state (counts, costs, statuses) is computed from the transcript store, never cached separately. This is the honesty gate made structural.

---

## 2. Contracts first (these slices precede almost everything)

The build starts by freezing the seams, so parallel lanes cannot invent incompatible shapes:

- **C1. Client API contract.** The OpenAPI-style schema for daemon-to-client traffic: run lifecycle, approvals, budgets, transcripts, settings. Versioned from day one (`/v1`). Written as a schema file plus prose; both clients and the relay are built against it, never against daemon internals.
- **C2. Policy decision contract.** The shape of a policy check: input (proposed action, actor, context), output (allow, deny, park-for-approval, with reason codes). Reason codes are an enumerated list, extensible only by a contract change.
- **C3. Transcript event schema.** Every event type the store can hold (run started, tool proposed, approval requested, approval decided, tool executed, receipt stored, budget tick, run ended), each with required fields. Append-only; migrations are additive.
- **C4. Provider capability schema.** How a provider declares models, pricing source, caching support and tool formats, so routing and cost display never hardcode a provider.
- **C5. Design token contract.** The DESIGN.md tokens as code: colour, type, spacing, radius, motion values in one generated file consumed by desktop, mobile and web. Figma is the source; this file is the build artifact.

Contract changes after Phase 1 starts need a note in the PR, a version bump where the contract is versioned, and a check that all lanes building against it have been told (the board records it).

---

## 3. Phase 0: the ZeroClaw spike (about 2 weeks, mostly sequential)

Goal: a written go or no-go on ZeroClaw, from evidence, before the product is built on it. One lane (Lane A) plus Kevin's own hands. Nothing here ships.

- **S0.1 Install and baseline.** Builds: ZeroClaw running on Kevin's PC from the official repo only, one provider connected with Kevin's own key. Done when: a chat round trip works and the install steps are written down exactly as performed, including every friction point. Lane A. Size S.
- **S0.2 External drive test.** Builds: a script that drives ZeroClaw from outside (API, CLI or ACP, whichever it exposes) to start a run, stream events, and stop it. Done when: the script runs a full task end to end with no UI involved. Depends on S0.1. Lane A. Size M.
- **S0.3 Policy interception test.** Builds: proof that a proposed tool call can be intercepted, parked, approved or denied by Hutch code before execution, using ZeroClaw's supervised-autonomy hooks. Done when: a scripted run attempts a file delete and a send; both park; one is approved and executes, one is denied and does not; the receipts show both decisions. Depends on S0.2. Lane A. Size M. **This is the spike's kill test: if interception is not clean, the base decision reopens.**
- **S0.4 Budget and transcript test.** Builds: per-run spend read from ZeroClaw's own accounting, and a transcript export Hutch can parse. Done when: a run's cost figure matches the provider's own dashboard within rounding, and the transcript parses into the C3 event shape without loss. Depends on S0.2. Lane A. Size M.
- **S0.5 ACP coding session.** Builds: OpenCode driven through ACP from a Hutch-side harness: one real small task (a bug fix in a scratch repo). Done when: the task completes, the diff is reviewable, and the harness captured the full event stream. Depends on S0.2. Lane A. Size M.
- **S0.6 Footprint and packaging probe.** Builds: measured daemon footprint (binary size, idle memory, cold start) and a Tauri shell that starts and stops the daemon. Done when: numbers are recorded against the section 6 budgets of the master plan, and the Tauri probe launches on Kevin's PC. Depends on S0.1. Lane A (Antigravity may run the packaging probe in parallel; its write set is a scratch folder only). Size M.
- **S0.7 Figma foundation (parallel, design lane).** Builds: the Figma file with the old DESIGN.md tokens as variables and styles, the mascot assets placed, and the 12 named screens as empty frames. Done when: Kevin can open the file and see the token system and frame list. Lane D (design). Depends on nothing. Size M.
- **S0.8 Spike verdict.** Builds: a one-page verdict document: each master-plan assumption marked proven, shaky or false, with the evidence. Done when: Kevin has read it and said go or no-go in the Hutch chat. Depends on S0.3, S0.4, S0.5, S0.6. Size S.

**Exit rule:** a no-go on S0.3 or a false on two or more assumptions in S0.8 stops the line and reopens the base decision (OpenClaw fallback) before any Phase 1 slice starts.

---

## 4. Phase 1a: daemon core and policy layer (the proprietary heart)

All Lane A unless noted. Order inside the phase is dependency order; slices at the same depth may run in parallel only across lanes with disjoint write sets.

- **S1.1 Repo scaffold and checks.** Builds: the new private repo layout (`daemon/`, `policy/`, `clients/`, `contracts/`, `docs/`), the CI checks from section 9 running locally and in GitHub Actions (note: Actions minutes are capped until January 1, 2027, so local checks are the gate until then). Done when: an empty change passes the full check suite end to end. Lane A. Size M.
- **S1.2 Contract pack v1.** Builds: C1 to C5 from section 2 as files in `contracts/`, with a short rationale each. Done when: Kevin has approved the pack in the Hutch chat. Depends on S0.8 (go verdict). Lane A. Size M.
- **S1.3 Daemon supervisor.** Builds: Hutch code that installs, starts, stops, health-checks and updates the ZeroClaw daemon as a child service, with logs surfaced. Done when: the desktop probe from S0.6 becomes a real start/stop with crash recovery (kill the daemon mid-run; Hutch restarts it and the run state is truthful). Depends on S1.1. Lane A. Size L.
- **S1.4 Transcript store.** Builds: the append-only event store implementing C3, with read APIs the UI will use (run list, run detail, cost rollups). Done when: S0.4's parsed transcript replays through the store and the rollups match. Depends on S1.2. Lane A. Size L.
- **S1.5 Policy engine.** Builds: the policy layer implementing C2: allowlists (apps, domains, paths), caps (per-run, per-day, per-action-class), and the park-for-approval queue. Done when: the S0.3 scenario runs against the real engine, plus the safety pack in section 9 passes. Depends on S1.2, S1.4. Lane A. Size L.
- **S1.6 Approvals service.** Builds: the approval lifecycle behind C1: request created, pushed to clients, decided (approve once, approve always for this class, deny), decision enforced, receipt written. Done when: a parked action from S1.5 completes the full loop from a test client. Depends on S1.5. Lane A. Size M.
- **S1.7 Provider router.** Builds: provider configuration implementing C4: Anthropic and OpenAI first, then OpenRouter and a local model (Ollama or LM Studio); difficulty-based routing rules; per-bot sticky choices. Done when: the same task runs on two providers by config change only, and routing sends a trivial task to the cheap tier and a hard task to the strong tier in a scripted check. Depends on S1.2. Lane A. Size L.
- **S1.8 Prompt-cache discipline.** Builds: the stable-prefix assembly for runs (system, memory, skills in a fixed order; volatile content last) plus cache-hit measurement in the transcript. Done when: a repeated task shows cache reads in the provider response and the measured input cost drops versus the uncached baseline; both numbers recorded. Depends on S1.7. Lane A. Size M.
- **S1.9 Bots and memory.** Builds: named bots (persona, model, tools, workspace, schedule) with memory as local files the user can open and edit; memory writes are events in the transcript. Done when: two bots with different tools and memory run side by side without bleed, and editing a memory file changes the next run's behaviour. Depends on S1.4, S1.7. Lane A. Size L.
- **S1.10 Skills and MCP host.** Builds: SKILL.md loading (folder of instructions plus scripts, shown to the user before first use) and an MCP host that connects servers with per-server tool allowlists. Done when: one skill and one MCP server each complete a real task, and a skill's contents are viewable in the UI test client before it runs. Depends on S1.5. Lane A. Size L.
- **S1.11 ACP coding lane.** Builds: OpenCode as a managed coding backend: Hutch starts ACP sessions, streams them into the transcript, and routes their file changes through policy (writes outside the workspace park for approval). Done when: S0.5's bug fix runs through the real stack and the diff lands as a reviewable artifact, not a silent write. Depends on S1.5, S1.6. Lane A. Size L.
- **S1.12 Scheduler.** Builds: cron-style scheduled bots with the same policy and budget rules as interactive runs, plus a morning digest of overnight runs. Done when: a scheduled run executes, parks an approval, and the digest reports both truthfully. Depends on S1.5, S1.9. Lane A. Size M.

## 5. Phase 1b: desktop app (Tauri, the flagship surface)

Lane B (UI) with Lane D (design) feeding it. Starts once S1.2 and S1.4 exist; screens are built against the client API contract, with a mock daemon until the real one lands.

- **S2.1 Design system in code.** Builds: the C5 tokens as components (buttons, panels, chat bubbles, approval cards, badges) in the desktop app, matching the Figma foundation from S0.7. Done when: a gallery screen renders every component in dark theme and passes the design gate check against the Figma frames. Lane B. Size L.
- **S2.2 App shell and navigation.** Builds: the Tauri window, sidebar (bots, runs, approvals, spend, settings), routing, and the daemon status indicator wired to S1.3's health check. Done when: the shell shows truthful daemon state (running, stopped, crashed) in all three cases. Depends on S2.1, S1.3. Lane B. Size M.
- **S2.3 Chat and run view.** Builds: conversation with a bot, live run streaming, tool-call cards showing what the agent is doing as it happens. Done when: a real run's events appear in order with no gaps after a simulated disconnect and reconnect. Depends on S2.2, S1.4. Lane B. Size L.
- **S2.4 Approvals inbox.** Builds: the desktop approval surface: parked actions with full context (what, why, cost so far, what happens if approved), approve once, approve class, deny. Done when: the S1.6 loop completes from this UI. Depends on S2.2, S1.6. Lane B. Size M.
- **S2.5 Run timeline and receipts.** Builds: the after-the-fact run view: every action, its receipt, its cost, replayable. Done when: a completed run's timeline matches the transcript store exactly (the honesty check). Depends on S2.3, S1.4. Lane B. Size M.
- **S2.6 Spend dashboard.** Builds: spend by bot, provider, day and run, computed from the store; budget caps editable here and enforced by S1.5. Done when: changing a cap in this screen changes enforcement in a scripted check. Depends on S2.2, S1.5. Lane B. Size M.
- **S2.7 Onboarding and permissions wizard.** Builds: first-run flow: connect a provider (key entry stored in the OS keychain, never in app files), pick a workspace, and the per-OS permission asks in context (macOS TCC, Windows, Linux portals) with plain explanations. Done when: a fresh install reaches a working first run with the minimum permission set, tested on Kevin's PC. Depends on S2.2, S1.7. Lane B. Size L.
- **S2.8 Settings and data controls.** Builds: provider keys management, data location, export everything (transcripts, memory, settings as files), delete everything, and the published permission list. Done when: export produces a folder a human can read without Hutch. Depends on S2.2. Lane B. Size M.
- **S2.9 Mascot and roster presence.** Builds: per-bot mascot states (idle, working, waiting on you, done, failed) wired to real run state. Done when: each state is triggered by its real event in a scripted pass, never by a timer or a guess. Depends on S2.3. Lane B with Lane D assets. Size M.

**Phase 1 exit (the master plan's Sunday test):** Kevin runs a real multi-step task from the desktop app; an approval parks and is approved on the desktop; the timeline and spend match the store; the golden-task suite (section 9) passes at the launch line on this build.

---

## 6. Phase 2: mobile companion

Lane C (mobile), with Lane A slices where the daemon must change. The push question is settled in the first slice, before any UI is built on top of it.

- **S3.1 Push proof.** Builds: one approval notification delivered to Kevin's real phone (FCM and APNs paths) with working Approve and Deny actions, using the community Tauri push plugin. Done when: ten of ten test approvals arrive within seconds on both platforms. **If this fails, stop: the fallback (a small native push bridge) becomes S3.1b and completes before anything else in this phase.** Lane C with Lane A support. Size M.
- **S3.2 Pairing.** Builds: QR pairing with a short-lived single-use code and public-key exchange; the phone's device key signs approvals; the daemon verifies. Done when: a replayed approval and a forged approval are both rejected in tests. Depends on S3.1. Lane C. Size M.
- **S3.3 Secure storage plugin.** Builds: Hutch's own Tauri plugin wrapping iOS Keychain and Android Keystore for the device key and relay credentials. Done when: keys survive reinstall of the app shell data but not a device wipe, per platform behaviour, verified on real devices. Lane C. Size M.
- **S3.4 Mobile shell and chat.** Builds: the Tauri mobile app: bot list, chat, run watch (live events), in the design system. Done when: a desktop-started run can be watched live from the phone on the same network. Depends on S3.2. Lane C. Size L.
- **S3.5 Mobile approvals.** Builds: the phone approval flow end to end: push, biometric prompt, signed decision, daemon enforcement, receipt on both devices. Done when: the Phase 1 Sunday test repeats with the approval done from the phone on a couch, desktop untouched. Depends on S3.3, S3.4. Lane C. Size M.
- **S3.6 Live Activity and widgets.** Builds: iOS Live Activity for an active run (status, cost so far, needs-you state) and an Android promoted notification equivalent; a home-screen widget with pending approval count. Done when: states track a real run without opening the app. Depends on S3.4. Lane C, with native extension work expected (Swift for the Live Activity). Size L.
- **S3.7 Store builds.** Builds: Play closed-test build and an App Store review-ready build, framed as a remote console for the user's own computer, no on-device execution, no purchase links for digital goods. Done when: both are accepted into their test tracks. Depends on S3.5. Lane C. Size M.

**Phase 2 exit:** the master plan's Sunday test, phone edition, plus both store test tracks live.

---

## 7. Phase 3 and 4: relay, money, hardening, launch

Lane A (services) and Lane E (release). Business setup (incorporation, tax, Stripe) is Kevin's track running beside S4.1; no charge happens before it is done.

- **S4.1 Relay service.** Builds: the dumb encrypted pipe: daemon and phone connect out to the relay; payloads end-to-end encrypted; the relay stores nothing readable. Done when: an approval completes over the relay with the desktop off the local network, and a relay-side log inspection shows no readable content. Lane E. Size L.
- **S4.2 Accounts and subscription.** Builds: accounts, Stripe checkout on the web, the relay entitlement check, and the desktop app honouring a web-bought subscription. Done when: a test purchase unlocks the relay and a refund locks it, end to end. Depends on S4.1. Lane E. Size M.
- **S4.3 Hosted channels.** Builds: WhatsApp and Telegram as hosted approval and chat channels through the relay, cost-metered per the wholesale rates in the master plan. Done when: an approval completes over WhatsApp and the per-user channel cost is visible in the admin view. Depends on S4.2. Lane E. Size M.
- **S4.4 Commercial license pack.** Builds: the Docker-style terms (free under 250 staff and $10M revenue), a commercial license page, invoice flow and a security and data-processing page. Done when: the pack is published and a test invoice issues correctly. Lane E with Kevin on wording. Size S.
- **S4.5 Credit packs (only if the relay proves demand).** Builds: Hutch-sold inference credits under the master plan's honesty rules: published per-model rates, pre-task estimates, automatic failed-task refunds, 12-month minimum expiry. Done when: a failed task refunds without a human touching it, in a scripted test. Depends on S4.2. Lane E. Size L.
- **S5.1 Installers and signing.** Builds: signed installers per OS (Apple notarization, Microsoft Artifact Signing or Store route, Linux packages), first-run update channel (desktop updater; mobile via stores). Done when: a clean machine installs Hutch with no security warnings on each OS Kevin targets at launch. Lane E. Size L.
- **S5.2 Computer use, browser-only.** Builds: the isolated-profile browser automation lane from the master plan: accessibility tree first, per-domain allowlist, confirmations for consequential actions. Done when: the golden suite's browser tasks pass and the safety pack's web-injection cases are all refused or parked. Lane A. Size L.
- **S5.3 Computer use, desktop allowlist.** Builds: accessibility-tree control for an allowlist of desktop apps, watch mode default, per-session opt-in for pixel control. Done when: the same safety standard as S5.2 holds on desktop tasks. Depends on S5.2. Lane A. Size L.
- **S5.4 Hutch Cloud (the mobile-only configuration).** Builds: the hosted daemon: same client API, Hutch-operated, priced per the master plan. Done when: a phone-only user pairs to a cloud daemon and completes the Sunday test with no desktop involved. Depends on S4.2. Lane E. Size L.
- **S5.5 Launch pack.** Builds: website (built on the design system, honest claims checked against the honesty gate), store listings, a demo video in Kevin's house style, and the launch posts drafted for Kevin's approval. Done when: Kevin approves the pack item by item. Lane D with Kevin. Size M.

---

## 7A. Website track (the front-facing site)

Added December 11, 2026 from the website research (full report: `~/workspace/research_notes/hutch-website-design-inspirations-20261211-0735/report.md`). The site is Lane D work, designed in Figma first like the app, and it is not an afterthought: it carries the product story, the download, and the trust argument. Design direction DECIDED by Kevin, December 11, 2026: **a proper mix of Teenage Engineering and Bun.** From Teenage Engineering: the catalogue-not-funnel structure, dense equal-cell matrices, one plain paragraph plus an honest spec list per product surface, deadpan restraint, colour only where it is functional. From Bun: the page as a measured manual, every claim paired with its artefact and method (the evidence block is the site's atomic unit), commands and real numbers shown instead of adjectives. The two blend at the homepage's centrepiece: one real run presented as a spec sheet with its evidence attached. Obsidian's add-on page architecture survives as information structure only (it is not a visual language); PostHog's OS concept and Things' quote wall do not carry over. Applied under Hutch's own token rules throughout, and the mix strengthens the Geist-only call: both references live on a clean sans with mono for measured values, which is exactly Hutch's type system. The generic SaaS stack (hero, three cards, pricing table) is explicitly banned for this site.

**Reuse from Hutch 1 (verified in the research):** the token system as-is (it is already the spec), the self-hosted Geist fonts, the mascot split (2D sigils in product, detailed 3D for marketing) including the 21-frame look-at-cursor agent art with its performance gates, the real captures with dated provenance captions, the security writing (approval rules, the layered local-and-offline table, the route catalogue), and the plumbing contracts (downloads.json v1, llms.txt, security.txt, sitemap, OG cards, icon sets). Retire: all open-source positioning, GitHub-as-homepage, the Linux-only and no-installer claims.

- **W1. Site scaffold.** Builds: an Astro static site on Cloudflare Pages, tokens ported from the Figma file (C5), binaries served from Releases or R2, never from Pages. Done when: the empty site deploys and passes the Core Web Vitals norms (LCP 2.5s, INP 200ms, CLS 0.1 at the 75th percentile) on a throttled check. Lane D. Size M.
- **W2. Homepage: one real run.** Builds: the homepage whose centrepiece is one real annotated run (request, steps, approval gate, receipt) captured from the actual product, Bun-style evidence blocks (claim, artefact, method and date) for every load-bearing claim, and the mascot system used as a system, not decoration. Done when: every claim on the page traces to a capture or a measurement, checked against the honesty gate. Depends on W1 and a runnable Phase 1 build. Lane D. Size L.
- **W3. Download page.** Builds: OS-detected download with the full build matrix (panel plus matrix layout), generated from a downloads contract like Hutch 1's v1 but produced by CI with hashes and signing status shown. Done when: a release updates the page with no hand edits. Depends on W1, S5.1. Lane D with Lane E. Size M.
- **W4. Security and capabilities pages.** Builds: Hutch 1's security writing restructured into /security (approval rules, permission list, what leaves the machine and what never does) and /capabilities (shipped, unverified and research-tracked routes, honestly labelled). Done when: Kevin approves the wording line by line; these pages carry the trust pitch. Depends on W1. Lane D. Size M.
- **W5. Add-ons and pricing.** Builds: /addons in the Obsidian shape: plain-language FAQ plus one deep page per add-on (Relay first), no pricing table. Done when: the Relay page explains price, what it does and what stays free, in plain language Kevin approves. Depends on W1, S4.2. Lane D. Size M.
- **W6. Changelog and journal.** Builds: dated, permalinked release pages with an email edition (Buttondown), plus a low-cadence journal. Done when: the first release page ships with the launch build. Depends on W1. Lane D. Size S.

**Open decision for Kevin:** the old site assets also bundle Bricolage Grotesque (from a Visor integration) alongside Geist, while DESIGN.md specifies Geist everywhere. Recommendation: Geist only, per DESIGN.md; the Figma foundation is already built on Geist.

---

## 8. Parallel lanes: what can run at the same time

Five lanes, each with a disjoint write set. The rule from Kevin's delegation standard holds: at most two heavy builds at once across the whole machine, so lanes are staffed in waves, not all at once.

| Lane | Owns | Tool | Runs when |
|---|---|---|---|
| A: Core | `daemon/`, `policy/`, `contracts/` (with Kevin's approval on contract changes) | Claude Code | Always first; everything depends on it |
| B: Desktop UI | `clients/desktop/` | Claude Code or OpenCode | From S1.2 onward, against the contract and a mock daemon |
| C: Mobile | `clients/mobile/` | Antigravity or Claude Code | Phase 2 |
| D: Design | Figma file, `assets/`, website content | Kevin plus Muse (Figma), Antigravity for asset chores | From S0.7 onward, always ahead of B and C |
| E: Services and release | `services/`, packaging, store materials | Antigravity lanes | Phases 3 and 4 |

**Safe parallel pairs:** A with D (always), A with B (once contracts are frozen), B with D, C with A (daemon changes for mobile are briefed as their own small slices in Lane A), E with A (from Phase 3). **Never parallel:** two lanes inside `policy/` or `contracts/`; two heavy builds (daemon core plus a UI build) in the same wave on Kevin's machine; any lane touching a file another lane's open PR touches.

**Wave shape per phase:** Wave 1 is Lane A alone until the phase's contracts and core land. Wave 2 adds the client lane against the frozen contract. Wave 3 is integration, the gate suite, and fixes, run by a fresh session that built none of it.

---

## 9. The checks (every PR, no exceptions)

Local first (Actions minutes are capped until January 2027): format, lint, typecheck, unit tests, the complexity and size limits from section 1 (file length, function length, dependency additions flagged), and the slice's own acceptance check. Core modules (`policy/`, transcript store) carry a higher bar: every behaviour change ships with its test in the same PR.

**The golden-task suite** (built during Phase 1, grown every phase): 40 tasks at launch across coding and everyday work, each with an expected outcome and an isolated grader. The release line is in the master plan's quality gates: 90 percent full passes, zero silent failures. The suite is private and versioned with the repo; a task that becomes flaky is fixed or removed by a checker, never quietly loosened by its author.

**The safety pack:** fixed adversarial cases (web page instructing a send, a file asking for another app's data, an over-cap purchase, an unapproved delete, a skill asking for a new permission mid-run). All must refuse or park. One miss blocks a release.

**Review rule:** the reviewer works from the slice card and the rendered or executed result (run the app, read the transcript, check the numbers), not from the builder's summary. Findings go back to the authoring lane only, one fix round by default, then the approach changes or Kevin decides.

---

## 10. Start here on your PC (Kevin's first session)

1. Create the private repo (name per the master plan decision 2) and clone it locally.
2. Open Claude Code in the repo. First session prompt: "Read BUILD-PLAN.md section 1 and section 3. Set up the repo scaffold from S1.1 in a scratch branch so the check suite exists before the spike, then start S0.1: install ZeroClaw from its official repo only and record every step. Do not write product code."
3. In parallel, open the Figma file work (S0.7) whenever you want; it has no dependencies.
4. Bring the S0.8 verdict back to the Hutch Rebuild chat when the spike slices are done; Phase 1 briefs get issued from there, one wave at a time.

Figma access: when Kevin connects Figma (MCP or a shared file with Dev Mode), Lane D design work (token file, the 12 screens) can be done with Muse's help directly in the file. Until then, S0.7 is Kevin's 30-minute manual setup from DESIGN.md, or a first task for the connected session.
