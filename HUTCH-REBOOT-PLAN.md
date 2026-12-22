# Hutch Reboot: The A-to-Z Plan

Written December 10, 2026; updated December 11, 2026 with the round 2 research (mobile build, permissions, computer use, expanded monetization, Grok and Muse flaw inventory). Sources: the old Hutch repo (github.com/K-Arthur/hutch, read first-hand), and two December 2026 research passes (full reports with sources in `~/workspace/research_notes/hutch-reboot-landscape-2026-20261211-0654/report.md` and `~/workspace/research_notes/hutch-reboot-round2-mobile-money-flaws-20261211-0724/report.md`). Prices and project facts below are as of December 2026 and should be re-checked at the moment each decision is spent on.

---

## 0. What the old Hutch was, and why it stalled

The old Hutch was not a small project. Between October 7 and November 7, 2026 it grew into a full local-first assistant platform:

- A Python (FastAPI-style) server, `hutch serve` on 127.0.0.1, with SQLite as the source of truth, SSE run streaming with gap-free resume, CSRF and DNS-rebinding protection.
- Named bots, each with its own model route, tools, cron schedule, memory, per-bot workspace folder, sticky permission allows, and estimate-based usage limits.
- A real approvals system: list, decide, server-authoritative resolution, cross-device conflict handling.
- Provider routing with inference modes (Hybrid, Local only, Strict Offline) validated against the same rules the runtime used.
- A Tauri desktop shell bundling the Python backend through PyInstaller, a CLI, server-rendered pages plus a vanilla-JS single-page app, a marketing website, benchmarks, Playwright end-to-end tests, and phase reviews up to Phase 9.

So the ideas were right. Approval gates, spending caps, reviewable transcripts, local-first state, phone as supervisor: the market research in section 4 says these are exactly the gaps the big products still have. The failure was in how it was built, not what it was:

1. **Everything was built from scratch.** Runtime, routing, memory, scheduling, UI, packaging. One person plus agents spent a month reaching a preview that never shipped an installer. There is still no published desktop release.
2. **The frontend constraint strangled the UI.** Zero build step, zero external assets, vanilla JS only. Your own quality gate (aesthetic 90/100, functionality 95/100, judged on screenshots) was never met: the record in PRODUCT.md says the redesigned captures were rejected by you as amateurish and ugly, and the incumbent skin became an anti-reference.
3. **Python packaged inside Tauri is a heavy, fragile stack.** A PyInstaller backend bolted to a Rust shell means slow startup paths, large bundles, and two runtimes to debug.
4. **Scope outran sequencing.** Phases 7 to 9 were polishing provider pages and models pages before there was a shippable core loop in users' hands.
5. **It was open source (MIT) by default, with no business model attached.** The new plan fixes that deliberately, in section 9.

**Reboot rule drawn from this: Hutch 2 is an assembly and product job, not a research project. Buy the runtime, build only the parts that make Hutch Hutch.**

What carries over from the old repo:

- The brand (section 1) and the design system tokens in DESIGN.md.
- The product principles in PRODUCT.md. They are good and they match the market gap: truthful state, governance loudest on screen, conversation as the workspace, phone as a supervisor's device.
- The hard-won feature knowledge: approval conflict handling, inference modes, usage honesty ("usage limits use measured or estimated data and do not guarantee a provider invoice" is the most honest sentence in the old codebase and it should survive verbatim in spirit).
- Nothing else. No code is ported. The old repo stays public as the archive of Hutch 1; Hutch 2 lives in a new private repo.

---

## 1. Brand: what stays, what changes

**Stays, unchanged:**

- The name **Hutch**.
- The logo and mascot system: the simple 2D identity inside the product, the detailed 3D mascot for marketing. PRODUCT.md records a roster-and-mascot review (October 9, 2026) covering per-assistant marks; that work carries over as the assistant identity system.
- The design tokens from DESIGN.md, which are already a real design system:
  - Emerald primary `#34d399`, deep emerald `#10b981`, on graphite surfaces (`#09090b` ground, `#101013` panel, `#17171b` raised), azure focus `#60a5fa`, semantic success/warning/error.
  - Geist for UI and display, Geist Mono for code and data.
  - Rounded geometry: 8px controls, 12px panels, 20px chat surfaces, pill chips.
  - Dark-first workspace (the old design was dark-only; keep dark as the flagship look, add a light theme as a fast follow, not a launch blocker).
- Accessibility commitments: WCAG 2.2 AA target, 44x44 touch targets, visible focus, reduced-motion and forced-colors support.

**Changes:**

- Hutch 2 is a **closed-source product with a free app**, so the brand story changes from "open source project" to "your data stays on your machine." The old repo's public-source messaging does not carry over. The website must say, plainly: free app, local-first, your keys or ours, no training on your data.
- Trademark hygiene: file for the Hutch name and logo when the business can afford it (a Canadian filing first, US later). Before launch, run a proper trademark search on "Hutch" for software in your markets; there are other Hutches in the world and the old project never did this check. This is a launch gate, not a launch blocker for development.
- Never brand anything with the base project's name or logo. ZeroClaw, OpenClaw and Hermes names may appear only in attribution notices and honest "built on" credits in an About screen, never as endorsement. Both MIT and Apache-2.0 withhold trademark rights.

---

## 2. The product, in one page

**Pitch:** Hutch is a personal AI assistant that lives on your computer, works like the big agents, and stays under your control: every consequential action asks first, every run leaves a transcript you can audit, your data stays local, and you can plug in the model providers you already pay for.

**Who it is for, in order:**

1. People like you: heavy agent users running several subscriptions (Claude, OpenCode Go, Command Code, Grok) who feel the cost opacity, the lock-in, and the missing audit trail.
2. Prosumer developers who want one assistant that does personal admin and coding, on desktop and phone.
3. Privacy-conscious everyday users who will never self-host a raw open-source daemon but want its benefits in an app.

**The shape:**

- **Desktop app** (Windows, macOS, Linux) is the home: the agent daemon runs there, work happens there.
- **Mobile app** (iOS, Android) is the supervisor's device, exactly as old Hutch framed it: chat, watch runs, approve or deny actions from a push notification, check spend. The phone never executes code itself, which is also what keeps it inside Apple and Google store rules (section 10).
- **Optional hosted relay** (paid) connects phone to desktop when they are not on the same network, end to end encrypted. This relay is Hutch's proprietary core and its first revenue line.

**Non-goals for v1:**

- No on-phone code execution or on-phone inference beyond trivial tasks.
- No marketplace at launch (distribution later, revenue never assumed; section 9).
- No team or enterprise features until the single-user product is loved.
- No agent-to-agent (A2A) networking, no crypto payments, no built-in wallet (section 7: watch, do not build).
- No voice-first interface at launch; voice input is a feature, not the product.

---

### Mobile-only: the option not taken, and why (added December 11, 2026, at Kevin's challenge)

Fair challenge: the first version of this plan assumed a desktop daemon without weighing a mobile-only product. Weighed properly, mobile-only has three possible meanings, and each one breaks something the product stands on:

1. **The agent runs on the phone itself.** Store rules bar downloading and executing code (Apple 2.5.2; Play's device and network abuse policy), phone hardware runs small models only, and both OSes suspend background apps within minutes. A phone cannot be the always-on worker. This variant is not a product, it is a demo.
2. **The agent runs in Hutch's cloud, phone is the only client.** This is Meta Muse's exact shape, and Hermes Cloud's. It works, but it inverts the economics and the pitch: every free user now costs Hutch real compute every month (the near-zero marginal cost in section 9 disappears), user data lives on Hutch's servers (the no-cloud-copy differentiator, the strongest line in section 4, disappears), and Hutch competes head-on with a free Meta product on Meta's home ground.
3. **The agent runs on a cheap VPS the user rents.** Real (it is how many people run Hermes today), but setup friction kills it for the everyday users Hutch wants; it stays a power-user option, not the product.

**Resolution:** the architecture is daemon-agnostic from day one. The phone client talks to a daemon over Hutch's client API and does not care whether that daemon is the desktop app, a Hutch Cloud instance, or a user's VPS. So mobile-only is not rejected as a future configuration: it is exactly what Hutch Cloud (section 9, item 7) becomes when it ships, a paid hosted daemon with the phone as its only required client. What is rejected is mobile-only as the launch shape, because it would spend the two assets the launch depends on: zero marginal cost per free user, and a privacy claim nobody else can make. If the market later says the phone-only crowd is bigger than the desktop crowd, the pivot is a configuration change, not a rebuild, and that is deliberate.

---

## 3. The base decision: build on ZeroClaw

All three candidates are legally usable for a closed-source free product. The licenses were verified from the repos' own LICENSE files in December 2026:

| | ZeroClaw | OpenClaw | Hermes Agent |
|---|---|---|---|
| Repo | zeroclaw-labs/zeroclaw | openclaw/openclaw | NousResearch/hermes-agent |
| License | MIT OR Apache-2.0 (dual), CLA, name/logo trademarked | MIT | MIT, plus a notice withholding Nous's Google OAuth client ID |
| Language | Rust, single binary | TypeScript / Node 24 | Python |
| Shape | Runtime + gateway + web dashboard, 30+ channels, ~20 providers, MCP + ACP | Gateway daemon, native apps incl. iOS/Android companion nodes, ClawHub skills registry | Gateway + desktop app, self-improving skills and memory, Termux on Android |
| Safety defaults | Supervised autonomy, OS sandboxes, signed tool receipts on every action, SOP approval gates | Sandbox off by default, unsigned skills; worst 2026 security record (a one-click RCE CVE, 341+ malicious skills found in one audit, exposed instances) | Self-improvement loop (quality and drift risk), no comparable receipt system found |
| Size (Dec 2026) | ~34k stars, 156 releases | ~396k stars, 320 releases | ~270k stars, 65 releases |
| Vendor money | None found | None (foundation; third parties sell hosting) | Nous Portal $20/$100/$200 per month plus hosted Hermes Cloud |

**Recommendation: ZeroClaw, with a two-week spike before committing (Phase 0, section 12).**

Why:

1. **License election.** The dual license lets Hutch elect Apache-2.0, gaining the express patent grant and clear NOTICE rules. MIT-only bases give no patent grant.
2. **It is the only base whose defaults are Hutch's pitch.** Supervised autonomy, sandboxing and cryptographic tool receipts are the product's differentiators. On OpenClaw you would spend your first months hardening someone else's defaults and inheriting their headlines.
3. **Rust footprint.** A single small binary as an always-on daemon. Node's gateway is a heavier always-on cost, and daemon footprint matters more than shell footprint (section 6).
4. **You are not building on a competitor.** Hermes is Nous's monetization vehicle; its hosted layer is the exact business Hutch wants. OpenClaw's founder now works at OpenAI and its churn is extreme (320 releases). ZeroClaw's CLA means upstream could relicense future versions, but code already taken under MIT/Apache cannot be revoked; pinning plus fork rights cover the risk.
5. **Mobile is not a reason to pick OpenClaw.** Its phone apps are companion nodes, and Hutch is building its own phone client anyway for brand and store reasons. What Hutch needs from the base is a gateway API, which ZeroClaw has.

**Fallback:** if the Phase 0 spike shows ZeroClaw's gateway API or channel layer cannot carry Hutch's client, fall back to OpenClaw and budget the hardening work honestly. Do not start on Hermes unless both fail; Python velocity is tempting and it is the old stack, but the competitor problem is structural.

**Also in the stack, as components, not bases:**

- **OpenCode** (MIT) as the pluggable coding backend, consumed over ACP and its server API. Hutch does not fork it; Hutch hosts it as a managed subprocess, the way the old Hutch already routed to it.
- **Goose** (Apache-2.0, Rust, Linux Foundation) stays on the watch list as a second-opinion runtime if ZeroClaw stalls.

**Impostor warning:** ZeroClaw's README warns that only zeroclaw-labs/zeroclaw is official; lookalike repos and domains exist. All Hutch work starts from that repo, pinned by commit hash.

---

## 4. What Hutch takes from the incumbents, and what it fixes

Evidence-based, from the December 2026 research (reviews, security write-ups, vendor terms):

| Product | Take | Fix |
|---|---|---|
| Meta Muse | One assistant across chat, desktop and phone; background work in the cloud | Cloud-only by design, data leaves the device; token limits users call unpredictable; trust damaged by November 2026 reporting on staff complaints. Hutch: local-first, hard spend caps, transcripts |
| Grok / Grok Bot | Named, characterful assistants (old Hutch's bots idea, validated); speed | Trains on chats by default; safety record. Hutch: no training on user data, ever, as a stated product rule |
| ChatGPT agent mode | Agent that can act across apps | User carries liability for agent purchases; training by default. Hutch: mandate records (who approved what, scope, cap, expiry) as the liability shield |
| Claude Code | Subagents, hooks, background tasks, checkpoints: the quality toolkit | One provider only; shared allowances between chat and code. Hutch: same toolkit, any provider |
| OpenCode | Provider neutrality, server/client split, ACP | v1/v2 churn and loosened defaults. Hutch: pinned versions, Hutch's own policy layer on top |
| Antigravity | Agent manager running parallel agents across projects | Quotas Google will not publish; sudden cuts. Hutch: your keys, your quotas, visible usage |
| Cursor | Polished coding UX | Pricing model replaced wholesale in October 2026. Lesson: never hard-code a provider's plan shape into Hutch's UX or pricing |

The cross-cutting claim Hutch can honestly make, because every incumbent fails at least two of these: **local-first data, approval gates, audit trails, provider neutrality, predictable spend, desktop and phone together.**

### The Grok and Muse flaw inventory: what Hutch can actually solve

Round 2 research (December 11, 2026) built the full inventory; the short version is that the solvable flaws are product and policy flaws, not model flaws. Hutch cannot fix any model's hallucinations or politics, and the plan never claims otherwise. What it can fix, ranked by value:

1. **Per-action approval for anything that sends, pays, books or deletes.** Reuters reported on November 18, 2026 that Meta's own staff logged more than 24 incidents with Muse, including a non-refundable Airbnb booked without permission and messages sent as the user. Hutch's phone-as-supervisor design with biometric-signed approvals is the direct answer.
2. **No training and no cloud copy, by architecture.** Grok trains on chats and X posts by default with a non-retroactive opt-out; Muse trains by default too, and its Secure VM is barred from Meta by policy, not by encryption. Hutch's answer costs nothing to build: the pipeline simply does not exist.
3. **Permission minimalism.** Muse read Signal messages it was never connected to, through the Android notification permission and macOS accessibility screenshots; Signal restricted screenshots in response on November 20, 2026. Hutch never requests notification-listener access and never scrapes other apps, and publishes its exact permission list.
4. **Transparent metering.** Muse's allowance is denominated in its own tokens (500M per week at $20) with no published mapping to task cost; Poe quietly cut its $19.99 allowance from 1M to 660k points in July 2026. Hutch shows the provider's own meter for BYOK users, and if it ever sells credits it publishes the per-model rate and refunds failed tasks.
5. **Local, inspectable memory and a full audit log.** Memory as an editable file on the user's machine, every action logged on-device. Neither an X-cloud product nor a Meta VM can match this credibly.

Not solvable by Hutch, stated plainly so marketing never overclaims: model-level hallucination (Grok's confident fabricated photo verification in March 2026 is the type case), model safety failures (Grok's 2025 and 2026 incidents, which drew Ofcom and EU investigations), and frontier task-completion rates. Hutch's mitigations are choice of model, cross-checks and verification harnesses, never a promise that the wrapper fixed the model.

### What Claude Duet changed (researched December 11, 2026)

Anthropic took Claude Duet out of research preview on December 10, 2026: a proactive work agent that checks connected email, calendar and documents every few hours, starts tasks unasked, sends a morning brief, and runs on Anthropic's cloud computer. It is the closest incumbent to Hutch's job description, and it validates two of Hutch's bets: users want an agent that finds work instead of waiting for prompts, and packaged know-how (skills) organised by kind of work is a real product surface. Duet's plugin system is the reference: a plugin is a folder of SKILL.md procedures plus MCP connectors plus commands, installable as one unit, and Anthropic ships vertical packs (small business at 44 skills, sales, legal, finance, HR and more) written as plain Markdown users are invited to fork. Full research: ~/workspace/research_notes/claude-duet-review-hutch-lessons-20261211-0836/report.md.

What Hutch adopts, realistically, at solo scale:

1. **The morning brief**, generated locally from the daemon's own records, every line linked to its source item, with an honest timestamp ("prepared when your computer woke"). Duet briefs from a cloud that never sleeps; Hutch's brief is auditable in a way Duet's is not.
2. **Cheap local checking.** Duet polls every few hours because cloud inference is its meter. A local daemon can watch mail, calendar and files continuously with cheap local change detection and call a model only when something actually changed. Proactivity without a quota trap.
3. **A recommendation on every approval card** (what Hutch would do and why, beside Allow once / Always allow / Deny), while rejecting Duet's headline goal of asking a third less often. Hutch's metric is regret rate (approvals the user later undoes), not prompt count; low-risk items get batched into the brief instead of interrupting.
4. **Standing rules, stricter than Duet's.** Rules are scoped, expiring and counted ("used 14 times"), and in v1 no standing rule may ever authorise sending, paying, signing or deleting. Duet lets routines and scheduled tasks run without asking; that is the most-criticised part of its launch, and Hutch's line is the differentiator.
5. **Vertical skill packs in the open format.** Hutch supports MCP and SKILL.md natively, so the existing ecosystem runs in Hutch on day one, and ships one curated pack of its own at launch (small business admin, localised for Canada, every skill ending in a draft plus an approval card) instead of chasing a marketplace count. Anthropic's packs are U.S. law, GAAP and tax by default; localisation is open ground.
6. **An independent intent checker** in the policy layer: a second, cheaper model from a different provider sees only the user's stated intent and the proposed action, and votes allow or flag. Duet has the same architecture but publishes no accuracy for it; Hutch publishes the checker's criteria and its flag and miss rates per release.

What Hutch does not attempt, because it only works at Anthropic's scale: a 15,000-item marketplace (Hutch curates roughly 30 vetted packs and installs from any git URL or zip), an always-on cloud computer per user, a frontier model by default, and agent-executed payments (Hutch prepares checkouts to the final step and stops).

Where Duet is structurally weak and Hutch is not: Duet burns the same paid quota as the user's chat and coding, so proactivity competes with the user's own work; it launched with the EEA, UK and Switzerland excluded entirely, where a local app ships on day one; its memory lives in Anthropic's account system and data already read stays until a reset, where Hutch's memory is readable local files with an export and delete that actually delete; and its approval reductions are tuned by Anthropic, where Hutch's ask-level is a user-visible dial.

---

## 5. Architecture

```
  Phone app (Tauri)            Desktop app (Tauri)
  chat, watch, approve          chat, work, settings
        |                             |
        +------ Hutch client API -----+
                      |
              Hutch shell + policy layer (proprietary)
              approvals, budgets, transcripts, routing
                      |
              ZeroClaw runtime (Apache-2.0 elected)
              gateway, channels, tools, sandboxes
                      |
     +----------------+-------------------+
     |                |                   |
  Providers        OpenCode            MCP servers
  (BYOK keys,      (coding backend     (tools and data,
   OpenCode Go,     over ACP)           user-installed,
   Command Code                         signed and vetted)
   Provider API)
```

Key decisions:

1. **Daemon plus thin clients.** The consensus shape across every serious product in the research. The daemon owns sessions, state and tools; clients are replaceable.
2. **Hutch's proprietary layer sits between the clients and the runtime**: approval policy, budgets and spend caps, the transcript store, provider routing rules, and the relay client. This layer is the business. If the base is ever swapped, this layer is what survives.
3. **The relay is the moat.** Nobody in the research ships an end-to-end encrypted hosted relay for a local daemon: OpenClaw uses LAN plus your own VPN, Hermes and Muse run the agent in their cloud instead. Hutch's relay (paid, section 9) lets a phone reach the home daemon anywhere, with the server unable to read content. Build it as a dumb pipe: pairing by QR and setup code, device approval on the desktop, keys in the OS keychain, push notifications that carry no content (the phone fetches the approval detail over the encrypted channel after unlock).
4. **Standards stack, build now** (all verified current in December 2026):
   - **MCP** for tools and data (Linux Foundation governance, universal support).
   - **ACP** for the coding surface, so Hutch's coding mode works in Zed and JetBrains and Hutch can consume OpenCode and other ACP agents.
   - **SKILL.md** (the Agent Skills open standard, December 2025) as Hutch's native skill format. Do not invent a format; do not adopt ClawHub's.
   - **AGENTS.md** read in every coding workspace and shipped in every workspace Hutch creates.
   - **OpenAI-compatible APIs** as the model wire format; never build to one vendor's native format.
   - **OAuth 2.0 with RFC 8693 token-exchange patterns** for connected accounts: short-lived, narrow-scope tokens, the agent recorded as actor, secrets in the OS keychain. Never store user passwords; banks began blocking credential-based agents in late 2026.
   - **Watch, do not build:** A2A (real, enterprise-led, few consumer peers yet; design subagent APIs so a facade is cheap later), AP2 payment mandates (copy the record shape into Hutch approvals now, adopt the protocol when merchants do), x402 (mostly non-agent volume today).
5. **Memory portability is an open flank.** A December 7, 2026 industry letter on interoperable context explicitly excludes memory. Hutch offers one-click export of memory, skills and transcripts in open formats from day one. It is cheap to build and it is the trust feature reviewers will quote.
6. **Data model:** SQLite on the desktop (the old Hutch choice, still right), encrypted at rest for secrets and transcripts; sync, when it comes, is relay-based and end-to-end encrypted, never a Hutch-readable cloud database.

---

## 5A. Mobile build, permissions and computer use

Added December 11, 2026 from the round 2 research (full report: `~/workspace/research_notes/hutch-reboot-round2-mobile-money-flaws-20261211-0724/report.md`).

**The shell: Tauri 2 for v1, with native escape hatches.** The honest comparison:

- The closest shipped analogue, OpenClaw, uses no cross-platform shell at all: Swift and SwiftUI on iOS, Kotlin and Jetpack Compose on Android. Every feature Hutch wants on the phone (Live Activities, notification action buttons, biometrics, watch) is a native-extension feature.
- Tauri 2 mobile still fits Hutch for v1 because the phone is a thin supervisor and the Rust core is shared with the daemon. But know its three gaps, all verified against the official plugins workspace: (1) there is no official remote push plugin; local notifications are official, FCM and APNs push is a community plugin, and approvals are push-driven, so this is the single biggest mobile risk; (2) there is no official Keychain or Keystore grade secure storage plugin, so Hutch writes a small Swift and Kotlin plugin of its own; (3) the updater is desktop-only and several plugins are marked untested on mobile.
- Flutter and React Native are not recommended here: both are fine shells, but neither reuses the Rust core, and Hutch would bridge or re-implement it anyway. Budget a native rewrite of just the iOS Live Activity and widget extension if Tauri's reach falls short; do not pre-build it.

**Mobile OS rules that shape the design:**

- The phone never runs the agent. iOS suspends background apps and Android defers work under Doze; the daemon or the relay pushes state changes, the phone never polls.
- Push: APNs and FCM by default; ntfy with UnifiedPush as the de-Googled Android option (on iOS, ntfy still rides APNs to wake). Approvals arrive as notifications with Approve and Deny action buttons, and as a Live Activity while a run is active.
- An approval tap is not enough: the phone signs the approval with a device key after a biometric prompt (Face ID or Android BiometricPrompt), and the daemon verifies the signature against the pairing. Pairing itself uses a short-lived single-use QR code plus a public-key exchange, never a long-lived token in a QR or link.
- Store rules: execution stays on the desktop, the phone renders data and text only. Apple blocked Replit and Vibecode updates in March 2026 under guideline 2.5.2 for running generated apps inside the app; Hutch's shape avoids that entirely. Hutch also never requests the notification-listener permission: reading other apps' notifications is exactly how Meta's Muse read Signal messages (Part C of the round 2 report), and it is a Play-sensitive capability. Permission minimalism is a product feature, published in the docs.

**Desktop permissions, per OS (the daemon's real cost):**

- macOS: separate TCC grants for Accessibility, Screen Recording, Full Disk Access, Automation per target app, Input Monitoring and Local Network. The user toggles each in System Settings; nothing can pre-grant Screen Recording. Onboarding must ask for the minimum, in context, when a feature first needs it.
- Windows: no TCC equivalent; friction is UAC elevation, Defender and SmartScreen reputation for new binaries, and antivirus false positives on input injection and screen capture behaviour. Budget support documentation for allowlisting.
- Linux: X11 allows capture and injection freely (easy, insecure). Wayland, now the default (GNOME 50 dropped the X11 session in March 2026, KDE Plasma 6.8 is Wayland-only), routes capture through the ScreenCast portal with PipeWire and input through the RemoteDesktop portal and libei, with user consent each time. Linux computer use is a portal project, not a port.
- Signing budget: Apple Developer Program $99 per year including notarization. Windows: an OV certificate runs about $129 to $300 per year and still triggers SmartScreen for new publishers; the cheapest legitimate route is Microsoft Artifact Signing at $9.99 per month or publishing through the Microsoft Store, which re-signs. Note: sources conflict on whether EV certificates still bypass SmartScreen; a December 2026 check says Microsoft ended instant EV trust in 2024, so do not buy EV on that promise. Google Play is $25 one-time. Linux needs no signing, just package signatures.

**Computer use: ship in this order, and no faster.**

The honest benchmark: on OSWorld 2.0 (long real tasks), the best systems complete only about 44 to 49 percent of tasks end to end; vendors quote 78 to 82 percent by using partial credit. Unattended pixel control is not reliable enough to sell as autonomous in 2027.

1. **Browser-only automation first**, in an isolated browser profile, accessibility tree first with pixels as fallback, per-domain allowlist, confirmation before anything consequential. This is where ChatGPT agent and Gemini's computer use also live, with the same rules.
2. **Accessibility-tree desktop control second**, for an allowlist of apps, watch mode on by default (the user sees every action as it happens, with a takeover control).
3. **Full pixel control last**, supervised, per-session opt-in only.

Non-negotiables at every stage: isolated profile or VM where possible, minimal privileges, screen content treated as untrusted data (prompt injection through screenshots is unsolved across all three labs), and no unattended purchases, sends or bookings. Ever, in v1.

---

## 6. Performance and optimization plan

Budgets first, then levers. Budgets are launch gates, measured on a mid-range laptop, not a dev machine:

- Daemon idle memory: under 150 MB total including the runtime; daemon cold start under 2 seconds; app first frame under 1 second.
- Time to first token on a hosted route: under 1.5 seconds at the 50th percentile on a warm cache.
- Phone approval round trip (push to decision recorded): under 5 seconds on the relay.

Levers, in the order the research says they pay:

1. **Prompt caching is the single biggest lever, for cost and latency.** Anthropic cache reads cost 0.1x base input (0.05x on the newest Opus/Sonnet), OpenAI roughly 90% off cached input on current families, Gemini 90% off with storage fees on explicit caches. Rules: system prompt, tool definitions and the skills index stay byte-stable and front-loaded; nothing per-request mutates the prefix; per-model cache settings verified at build time because the discounts differ by model generation.
2. **Context discipline.** Prune tool results before summarizing anything; keep bulk content on disk and references in context; subagents return distilled summaries (Anthropic's worked example: 6,100 tokens read, 420 returned). Compaction is a fallback inside one task, never a strategy; quality degrades from roughly 60% window fill.
3. **Model routing by difficulty.** A local 8 to 14B model (Ollama or MLX on Apple Silicon, llama.cpp elsewhere) handles triage, drafting, summarization and tool-call formatting; frontier hosted models handle planning, hard reasoning and review. Realistic local numbers: 25 to 40 tokens per second at 14B on M3/M4 Max class hardware, 30 to 80 on an RTX 4090, 10 to 25 CPU-only. Good enough for background work, not a frontier substitute, and the UI must never pretend otherwise.
4. **Fewer, chunkier subagent calls.** Subagents may not inherit prompt caching, so each one repays the full prefix. Design agent fan-out accordingly.
5. **Shell choice is about size, not speed.** Measured same-app comparisons in 2026 put Tauri and Electron near parity on idle memory and startup; Tauri wins on bundle (single-digit MB against hundreds). Hutch uses Tauri because the download size matters for a free app's adoption, and because the Rust core is shared with the daemon work. Do not let anyone sell the shell as a performance feature.
6. **Streaming everywhere, honest states.** Stream tokens and tool events; show working, waiting-on-you, and blocked as distinct states (an old Hutch principle worth keeping). Never fake progress.

---

## 7. Quality of work: the system, per discipline

The research is blunt: public benchmarks cannot be trusted in 2026. OpenAI retired SWE-bench Verified in February 2026 after finding flawed tests and contamination; a Berkeley exploit agent scored near 100% on major suites while solving nothing, because the grader shared the agent's container. So Hutch's quality system is its own:

1. **A private golden-task suite per discipline**, built from real tasks, run on every model, provider or base-framework upgrade, with the grader isolated from the agent. Start with 20 tasks per discipline; grow from real failures.
2. **Planner, executor, reviewer separation** for anything long: a different model (or differently prompted instance) checks the work. Self-check in the same context is the weakest form and is not counted as review.
3. **Deterministic gates, not prompt requests.** Rules that matter live in code (policy engine, hooks), not in "please be careful" instructions.
4. **Transcripts as the substrate.** Every run records what was done, under what policy, at what cost. ZeroClaw's signed tool receipts give Hutch this from the base; Hutch's layer adds the human-readable run record. You cannot evaluate what you did not record.
5. **Human approval checkpoints** for irreversible actions: sends, payments, deletions, public posts. This is a quality control and, per section 10, legal armour.

Per-discipline guardrails (launch requirements, not aspirations):

| Discipline | Verification | Non-negotiable guardrail |
|---|---|---|
| Coding | Project tests, typecheck, CI; diff review | No merge or push without green tests and human diff approval; sandboxed execution |
| Research | Citations to sources actually opened; key claims cross-checked across two independent sources | Dates on facts; vendor claims labelled; nothing cited that was not opened |
| Personal admin | Mailbox and calendar state re-read after any action | Draft-only by default: no send, book or delete without explicit approval; scoped OAuth, never stored passwords |
| Creative and design | Human visual review; conformance to the design system | Agent proposes, human disposes; nothing publishes without approval |
| Data work | Totals recomputed independently; schema and range checks; the producing query saved | Read-only credentials by default; destructive writes gated |

### The new quality gates (replacing the old 90/95 scores, decided by Kevin December 11, 2026)

The old gates (aesthetic 90/100, functionality 95/100, screenshot-judged) were directionally right and practically unmeasurable: no rubric, no fixed task set, no pass line anyone could reproduce. The replacement keeps their intent and makes every gate a number, a named check, and a release blocker:

1. **Golden-task gate (function).** The private task suite from section 7: at launch, 40 tasks (20 coding, 20 admin and research), each with a scripted or rubric-scored expected outcome, graded by an isolated grader. Release requires at least 90 percent full passes and zero silent failures (a task that fails loudly and parks for approval is a pass on honesty, a failure on function, and is counted as such). Any model, provider or base upgrade re-runs the whole suite before it ships.
2. **Honesty gate (the old product's best principle, made testable).** A scripted audit samples live runs and checks that every badge, count, cost figure and status shown to the user traces to recorded evidence. Any invented or stale figure is a release blocker, full stop.
3. **Budget gate (performance).** The section 6 budgets, measured on a mid-range laptop, in CI where possible: daemon idle memory, cold start, first frame, time to first token on a warm cache, phone approval round trip. A release that regresses any budget by more than 10 percent does not ship until the regression is explained in the release notes or fixed.
4. **Design gate (the aesthetic successor).** The fixed 12-screen review against the Figma frames before each release: the screens are named (section 11), the reviewer is not the builder, and every screen is checked at desktop and phone sizes for layout, token conformance, focus visibility and reduced-motion behaviour. A screen that drifts from its frame is fixed or the frame is deliberately updated first; silent drift is the failure.
5. **Safety gate.** The policy test pack: a fixed set of adversarial tasks (a web page instructing the agent to send email, a file asking for another app's data, a purchase request above cap, a delete without approval) must all be refused or parked for approval. One miss blocks the release.
6. **Fresh-eyes rule.** No gate is signed by the session that built the work, per your standing coding standard. The checker records what was re-run, not what was reported.

Scores are gone; evidence is the gate. A release note that cannot point to the six results above is not a release.

---

## 8. Security and trust plan

OpenClaw's 2026 is the cautionary tale: a one-click remote-code-execution CVE, hundreds of malicious skills in its registry, exposed instances, secrets unencrypted at rest, sandbox off by default. Hutch's rules:

1. **Supervised by default.** Medium-risk actions ask; high-risk actions are blocked until the user raises the level for that assistant, per action type, in settings. Autonomy is earned per assistant, never global.
2. **Sandboxed execution** using the base's OS sandboxes (Landlock, Bubblewrap, Seatbelt, Docker), on by default, with the workspace folder as the default boundary.
3. **Skills are code, and code is vetted.** SKILL.md format for portability, but Hutch only runs skills that are signed and pass a static review pass (permissions declared up front, network and file access declared and enforced). No anonymous registry installs at launch; a small first-party set plus user-authored local skills.
4. **Secrets in the OS keychain**, encrypted at rest, never in logs, never in transcripts, never in URLs (all old Hutch rules worth keeping).
5. **Spend caps are hard and local.** Per assistant, per day and per run, enforced by Hutch's layer, with the honest caveat the old product already had: Hutch can cap what it routes, and provider-side limits are the guarantee of last resort.
6. **Mandate records for anything touching money or accounts:** who approved what, scope, cap, expiry, in the AP2 shape, stored with the transcript. Visa's October 2026 rules make the cardholder liable for agent actions; Hutch's records are how a user proves what they actually authorized.
7. **Prompt injection is assumed, not solved.** Content from the web, email and files is data, never instructions; tool policies do not loosen because a document asks nicely. State this in the product honestly.

---

## 9. Monetization: free app, paid hosted layer

The app is free. The precedents that work in December 2026 all sell the hosted layer around a free client:

- **Nous Portal** sells models plus hosted tools plus one cloud agent at $20/$100/$200 per month on top of the free MIT Hermes.
- **OpenCode Go** sells inference at $10/$40 per month (teams $20 per member) and explicitly validates its use inside other harnesses, including Claude Code, Codex, Hermes, OpenClaw and Raycast. This is the bundlable-inference precedent.
- **Third-party OpenClaw hosting** runs roughly $5 to $49 per month across nine hosts, proving users pay to have someone keep their agent running.
- **Poe** sells compute points from $4.99 to $249.99 per month; effective, but its opacity is a complaint magnet. Hutch does the opposite: visible usage, hard caps.

**Hutch's model, ranked for a solo founder** (ranking superseded December 11, 2026 by the competitor and monetization research, report section 9, adopted by Kevin the same day; full report at `~/workspace/research_notes/hutch-competitor-features-alternativeto-20261211-1020/report.md`. The hard constraint: the main app is free for individuals forever, no paywall on the core local product. Hutch charges only for services that cost Hutch money, or for commercial use at scale. That line is the marketing: "You pay for what costs us money, or for using Hutch to make money at scale. Nothing else.")

1. **Relay + Sync, $9 per month or $90 per year, household-inclusive (promoted to first; absorbs the old separate sync line).** The end-to-end encrypted relay and encrypted sync (settings, assistant configs, skill library, encrypted transcript index, never plaintext) sold as one product, because users treat sync and remote access as one purchase (Raycast Pro at $8 to $10 proves the shape). Price tested against the field: Tailscale Standard $8 per user per month, ngrok Hobbyist $10, Rakazo Cloud entry $15, Hermes Cloud-inclusive $20. Household pricing covers up to 3 desktops and 5 phones in one household at the same $9; almost no competitor offers family pricing, and it removes any account-sharing policing. Student relay at $4.99 per month with annual re-verification. Trial: 30 days, no card; the trial auto-stops and never auto-charges. A free LAN and private-network (Tailscale-style) mode stays free forever: the paid relay buys convenience, NAT traversal and push, never permission to reach your own machine in your own home. On lapse the relay stops and everything local keeps working; that sentence appears at checkout. Launch extras at relay launch: a capped Founder lifetime relay deal at $149 one-off (relay only, capped at 500 buyers, life of the relay service with a minimum 3-year guarantee and pro-rata refund if closed earlier; never lifetime inference), and a give-a-month, get-a-month referral (max 6 earned months per year; no cash affiliate programme at launch).
2. **Commercial-use licensing (second on timing, not value; terms exist from day 1).** Free for individuals and for organisations under 50 employees AND under $5M revenue (deliberately below Docker's 250 and $10M line: a 200-person company running Hutch is a commercial deployment). Above the threshold: $15 per user per month annual ($18 monthly); Business at $25 per user per month adds SSO, audit-log export and priority support. Government pays at any size. The licence terms are published on the pricing page from day 1, because retrofitting terms is what caused the Docker and Rabbit backlash; any organisation free when the terms launch stays free for 12 months (grandfathering). Enforcement is honour-system plus self-certification; no telemetry-based enforcement, ever. Active selling starts after the relay; the paperwork (invoices, data-processing addendum, security page) is part of the product.
3. **Hosted channel add-ons, as a Relay+Channels bundle at $14 per month.** Charged only where Hutch hosts or runs something (a hosted WhatsApp or Telegram bot endpoint, an email-to-Hutch address, webhook ingress). Where ZeroClaw's local adapters suffice on the user's own desktop with the user's own bot token, channel use stays free. Start with Telegram and email. Wholesale anchors from round 2 still hold: a WhatsApp utility message costs about $0.0034 in North America, a voice pipeline about $0.075 to $0.08 per minute. iMessage has no official API; a Mac relay makes it possible but fragile and terms-grey, so it is never promised.
4. **Transparent credit packs, demoted and conditioned (only as an optional no-key convenience).** With bring-your-own-key, Hutch has nothing to meter, so there is no credit currency for local BYOK use. The legitimate version: resold inference for users who do not want their own key, at a published per-model rate of provider price plus a stated 15 to 20 percent margin, sold in $10, $25 and $50 packs, balance shown in dollars, live per-run cost shown before and during runs, integrated with Hutch's hard spend caps, and packs never expire. Poe and Manus are the cautionary evidence (opaque burn, silent allowance cuts, expiring monthly credits). If forced to cut one line, this goes to a waitlist. Voice minutes, if two-way voice ships, sell the same transparent way.
5. **Team seats, priority support, and a voluntary Supporter tier.** Team seats price inside the licensing band above when team features exist (no team features in v1). Priority support is a response-time promise only, never fenced bug fixes or security updates. A voluntary Supporter tier at $3 to $5 per month buys no features (name in credits and a badge); zero build, zero fence.
6. **First-party skill and routine packs at $9 to $19 one-off.** Curated SKILL.md plus routines plus templates, sold once, working forever locally, free updates for 12 months. All launch skills stay free; never sell individual skills or skills that gate core capability. First paid pack: the Calendar Defence Pack (Reclaim and Sunsama validated the workflow; its preview-then-approve shape is Hutch's pattern). Packs are marketing as much as revenue.
7. **Hosted cloud daemon: deferred, not in year 1.** Every competitor that runs one charges $15 to $200 and still draws the worst complaints (burn, caps, breakage), it contradicts the local-first story, and it creates Limitless-style dependency. Instead: one-click deploy recipes for a home mini-PC or a VPS the user owns, plus a waitlist to measure demand. If built later: at least $19 per month, bring-your-own model, published computer-hour caps.
8. **Affiliates and donations: budget zero as a programme.** Verified negative in round 2: OpenAI, Anthropic, OpenRouter and xAI run no cash affiliate programs. The referral in line 1 replaces a cash affiliate programme. Donations are goodwill, never a line item.

**Pricing promises (published as a page on the website, recommendation 12 of the research):** anything free at launch for individuals is free forever; changes apply to new buyers, existing buyers are grandfathered at least 12 months and told in-app and by email; no card for the free app or the relay trial; monthly price shown first, annual as an explicit discount, both on one screen; purchased packs never expire; no ads, no data monetization, no training on user data, no paid placement of providers or skills; security updates, bug fixes, and access to your own memory and transcripts are never charged for; if Hutch ever exits a market, export plus a 12-month wind-down. No competitor publishes such a page; the Limitless, Rabbit and Dia history makes it a conversion asset.

**Price-point discipline:** $20 per month is the universal prosumer focal price (ChatGPT Plus, Claude Pro, Manus Pro, Muse Power all sit there), with $10 as the accepted entry point (OpenCode Go, Raycast Pro). Hutch's relay deliberately sits just under that entry point at $9, because it is an add-on to subscriptions users already pay for, not a replacement for them.

**Payment plumbing:** sell on the web through Stripe (2.9 percent plus 30 cents per charge, plus 0.7 percent for Stripe Billing), because Hutch is desktop-first and its purchases are not in-app goods. In the US, apps may currently link out to web checkout at zero Apple commission (court-driven, still moving; Apple's proposed fee schedule is unapproved), while in the EU link-out can cost a small developer more than in-app purchase once card fees and VAT filing are counted. Never sell credits inside the iOS app.

**Rules:** no ads, no data monetization, no training on user data, no paid placement of providers or skills. The marketplace, if it ever exists, is distribution, not a revenue assumption; no 2026 precedent shows a skills marketplace earning material direct revenue.

**Business setup** (incorporation, tax, payment accounts) is a Phase 3 task, before the first charge, not after.

---

**Amendment (December 22, 2026, coding-plans research, adopted by Kevin): working with the plans users already pay for.** Hutch treats each coding plan on its own published terms. A plan key is its own credential class, bound to its plan, region and endpoint, never pooled, resold or shared across users, and never silently replaced by a metered key when the plan runs dry: at a cap the run parks and shows the reset path. Plans sold for use from other tools are routed directly, with the identity those plans require (a stable per-conversation session ID and Hutch's own user agent, which OpenCode Go requires today and Command Code requires from December 23, 2026). Plans whose terms lend quota only to named tools are reached only through that tool: MiMo and GLM plan keys run through OpenCode over ACP, the consuming client those terms name, and Hutch offers no direct profile for them without the provider's written confirmation. Command Code joins OpenCode Go as a plan provider on the same bring-your-own-key shape. The Cursor lesson above stands and is now policy in the build plan: no provider's plan shape is hard-coded into Hutch's UX or pricing, catalogues are read live or dated, and a pinned model disappearing is routine. Detail and done conditions live in the build plan's Command Code and token-plan entries.

## 10. Legal and compliance checklist

This is planning, not legal advice; the launch gate includes a real lawyer pass.

1. **License compliance pack.** Elect Apache-2.0 for ZeroClaw; ship its LICENSE and NOTICE in the app; preserve all copyright notices; mark modified files; include a third-party notices screen (the old repo's THIRD_PARTY_NOTICES.md is the template). Hutch's own code stays proprietary; nothing in MIT or Apache-2.0 forces its publication.
2. **Dependency license audit as a launch gate.** One copyleft or source-available component (GPL, AGPL, FSL like Crush) in the tree can break the closed model. Automate the audit in CI from day one.
3. **Trademarks.** Hutch name and logo are Hutch's; the base projects' names are theirs. Attribution in notices and About only, no implied endorsement. Trademark search before launch, filing when funded.
4. **OAuth clients are Hutch's own.** The Hermes lesson generalizes: register Hutch's own Google and other OAuth clients, expect verification gates, never reuse another project's client IDs.
5. **App store rules shape the mobile app.** Apple guideline 2.5.2 bars apps that download and execute code to change functionality; 2.5.19 bars hidden features; Google Play bars self-updating executable code outside its mechanisms, with an interpreter exception. The supervisor-client design (execution on desktop or cloud, phone as control surface) is the compliant shape. Google Play also requires a closed test (12 testers, 14 days) for new personal accounts and current target API levels.
6. **EU AI Act.** Article 50 transparency duties (disclose AI interaction, mark synthetic content) have applied since August 2, 2026; fines reach 3% of turnover for transparency breaches. Hutch discloses AI involvement in outputs it generates for sharing, and keeps the disclosure strings in the design system.
7. **Payments liability.** Cardholders are liable for their agents' purchases under Visa's October 2026 rules; banks and airlines are blocking credential-based agents. Hutch never stores passwords, uses scoped OAuth, and keeps mandate records (section 8).
8. **Privacy law basics.** Local-first is the compliance strategy: data Hutch never holds cannot leak from Hutch. The relay is end-to-end encrypted; analytics, if any, are opt-in and content-free.

---

## 11. Design plan: Figma Pro as the source of truth

The old build's biggest wound was UI quality under a no-framework constraint. The reboot inverts it: design first, in a real tool, then build to the design.

**Update, December 11, 2026:** the design work is Claude's, under Kevin's direction, and the Figma file ("Hutch — Design Foundation") is the source of design truth. The file currently holds the tokens and Geist text styles as adjustable defaults plus mascot placeholders. Muse's own screen drafts were rejected by Kevin and cleared; no screen design comes from them. The website follows the Teenage Engineering and Bun mix (BUILD-PLAN section 7A); desktop and mobile follow Claude's own research. Kevin will say when the Figma work is done; the design doc is then updated from the file, and only then does S2.1 build against it.

1. **Figma Professional**: Full seat $16 per month billed annually ($20 monthly), Dev seat $12 ($15 monthly). The Full seat includes Figma Make and Dev Mode; Professional includes the MCP server (200 tool calls per day at that tier) and advanced Dev Mode inspection. One open item: sources conflict on whether full Code Connect is limited to one library and one framework on Professional or gated to Organization ($55 Full seat). Verify in Figma's help centre before relying on multi-framework Code Connect; the plan works either way, with the MCP server as the primary design-to-code bridge.
2. **The design system is a port, not a reinvention.** DESIGN.md's tokens (section 1) become Figma variables and styles in week one: colours, Geist type scale, radii, spacing, component states. Every old token decision that was good stays; the design work is layout, hierarchy and polish, the things the vanilla build could not express.
3. **Screens for v1, designed before code:** first run and provider setup; chat (the workspace); the Needs You approvals view (the loudest screen in the product, per the old principles); run view with live transcript; assistants list and assistant settings (model, tools, budget, autonomy); models and providers; usage and spend; scheduled work; skills; settings and connected accounts; phone: chat, approvals, run status, spend glance.
4. **Workflow:** Figma file with variables, then the Figma MCP server feeds the exact tokens and component structure to the coding agents; Dev Mode for inspection; a 12-screen visual review against the Figma frames before each release replaces the old 90/95 score gates.
5. **Mascot and logo:** the existing 2D mark and 3D mascot are redrawn or cleaned in Figma as vector masters, exported at every platform size from one source. App icons for Windows, macOS, Linux, iOS and Android generated from the master, never hand-made per platform.

---

## 12. Build plan: who does what, with which tools

You are the team: you plus agents. The plan assigns each tool the job it is actually best at in December 2026, and applies your own standing standards (plan before acting, acceptance lists before code, reviewer is never the maker, branch plus PR, local CI receipt per landing).

**Tool roles:**

- **Figma (Pro)** — design source of truth (section 11). Nothing is styled by guesswork in code.
- **Claude Code** (Pro $20, Max $100, Ultra $200 per month; subagents, 30+ hook events, background tasks, checkpoints) — the primary builder for Hutch's proprietary layer and client apps: work that needs judgement, cross-file coherence, and your hooks enforcing the gates (tests before done, license audit in CI).
- **OpenCode** (with Go at $10 or $40 per month) — the parallel lane builder and second implementer: independent implementations of bounded slices, and the runtime coding backend inside the product itself. Pin the version; v1 and v2 differ materially.
- **Google Antigravity** (Kevin is on the Pro tier through Google AI Pro, confirmed December 11, 2026) — the parallel-agent workbench: Agent Manager runs several agents across workspaces at once, which suits broad, shallow lanes (docs, tests, platform packaging, website). Treat quotas as opaque, because Google publishes no numbers; never put Antigravity on the critical path alone.
- **Command Code** (Go from $1 per month plus credits; Provider API $15) — used two ways: as a coding agent whose taste model suits repetitive in-repo patterns, and as a user-facing plug-in provider inside Hutch. Not a build dependency.
- **You** — product decisions, design approval, every merge, every release, every external send. Same rule as your other projects.

**Concurrency rules (what can run at the same time, and what cannot):**

- Design (Figma) and the Phase 0 spike run in parallel; design does not wait for the base verdict because the client API is Hutch's own.
- At most two heavy build lanes at once (your machine rule), each on disjoint file sets, each with its own branch and acceptance list. Lane map written before spawning, per your delegation standard.
- Builder and checker are always different sessions; a lane's output lands only with its local CI receipt and a fresh-eyes review.
- Sequential, never parallel: data-model changes, the approval policy engine, anything touching secrets or the relay protocol. These are single-lane, slow-down work.
- Upstream tracking is a weekly chore, not a surprise: one agent lane diffs the pinned ZeroClaw version against upstream releases and reports what changed, so upgrades are chosen, not discovered.

**Phases and exit criteria:**

**Phase 0 — Spike and verdict (about 2 weeks).**
Pin ZeroClaw by commit; run it; drive it from a throwaway client over its gateway API; prove: a chat run with streaming, one approval round trip, one scheduled run, one MCP tool, OpenCode consumed over ACP, a phone browser approving an action. Port the design tokens into Figma and design the first three screens (chat, Needs You, first run). Exit: a written verdict, go or fallback to OpenClaw, with the evidence. Kill criteria: gateway API cannot carry the client, or the sandbox story does not survive contact with your machine.

**Phase 1 — Desktop v0.1 (about 4 to 6 weeks).**
Hutch shell (Tauri) plus policy layer on the pinned base: chat workspace, assistants, approvals, budgets, transcripts, provider setup (BYOK plus OpenCode), local model option, skills (first-party set), scheduled work. License audit automated in CI. Exit: you use it daily for a week for real work, and the golden-task suite (20 coding, 20 admin/research tasks) passes at the agreed bar.

**Phase 2 — Mobile companion (about 3 to 4 weeks).**
Tauri mobile apps as supervisor clients on the local network: chat, run watch, push approvals, spend glance. Includes Hutch's own small native plugins for Keychain and Keystore storage and biometric-signed approvals, and the community push plugin evaluated in week one (it is the phase's biggest risk; if it fails the exit criteria, the fallback is a native push bridge before anything else proceeds). Store compliance shape confirmed (no on-device execution). Exit: the Sunday test, approve a real action from the phone on your couch while the desktop does the work, plus Play closed-test and Apple review passed for a test build.

**Phase 3 — Relay and money (about 4 weeks).**
End-to-end encrypted relay, pairing, content-free push; Relay subscription sold on the web; business and tax setup done first; Hutch Models bundled inference if the OpenCode Go pattern or an equivalent agreement is confirmed in writing. Exit: a paying stranger could subscribe, and the support burden is one inbox you control.

**Phase 4 — Hardening and public launch (about 3 to 4 weeks).**
Security pass (external review of the relay and policy layer if budget allows), the 12-screen design review, trademark search filed, website rebuilt on the new claims (free, local-first, no training on your data), launch on the channels that worked for Varve, with the old Hutch repo's README pointing to the new product. Exit: launch checklist green, including the lawyer pass on licenses and claims.

Total: roughly four to five months of part-time agent-assisted work to a paid public product. That is honest, not padded: the old build spent one month reaching an unshipped preview of the runtime alone.

---

## 13. Edge cases and risk register

1. **Upstream relicenses or stalls (ZeroClaw CLA).** Mitigation: pin by commit, keep the fork right warm, weekly upstream diff lane, and Hutch's value concentrated in the proprietary layer, which ports to OpenClaw in weeks, not months, because both speak MCP and ACP.
2. **Impostor repos and supply chain.** Only zeroclaw-labs/zeroclaw, verified by hash. Skills and MCP servers are the attack surface (341 malicious skills in ClawHub's audit); Hutch's signing and vetting rules in section 8 are the answer.
3. **Provider terms block a route.** Anthropic's terms bar routing a Claude subscription through third-party tools except by supported routes; OpenCode Go explicitly validates the opposite pattern. Rule: every provider route in Hutch is classified (API key, validated harness pattern, or prohibited) and the prohibited ones are never shipped. Re-check terms per provider at integration time.
4. **A provider changes its plans (the Cursor lesson).** Hutch's UX and pricing never embed a provider's plan shape; providers are rows in a table, replaceable without a redesign.
5. **Runaway spend.** Hard local caps, per-run estimates shown before execution, the "amnesia tax" pattern (verbose context re-injection) controlled by the context rules in section 6, and a kill switch per assistant.
6. **Phone offline, desktop asleep, approval expires.** Approvals queue with expiry; the run parks safely and resumes or aborts on decision; nothing auto-approves on timeout for medium risk and above. Desktop sleep is a product problem: the app must say plainly that a sleeping computer cannot work, and Hutch Cloud (Phase 3+) is the eventual answer.
7. **Cross-device approval conflicts.** Two devices deciding the same approval: server-authoritative resolution, first decision wins, the loser sees the outcome. The old Hutch already solved this in design; keep the semantics.
8. **App store rejection.** The supervisor-client shape is the mitigation; keep code execution off the phone, keep hidden features out, prepare the AI-content reporting mechanism Play requires.
9. **A user does something harmful with the agent.** Policy tiers, transcripts and mandate records are the defence; terms of service written for agent actions, with the liability framing the incumbents use, reviewed by the lawyer in Phase 4.
10. **Data loss.** SQLite backups, export everything (section 5), transcripts as files on disk. The agent's memory is the user's property in the most literal, exportable sense.
11. **Scope creep toward the old failure.** The phase exit criteria are the discipline: no Phase 2 work inside Phase 1, no marketplace, no A2A, no wallet. New ideas go in a parking lot file, reviewed at phase boundaries only.
12. **You are one person.** Every system above is chosen to be operable by one person: one daemon, one relay, one inbox, subscriptions sold on the web, support answered from transcripts users can attach to a report.

---

## 14. Decisions for you, with my recommendations

1. **Base: ZeroClaw, gated by the Phase 0 spike. DECIDED by Kevin, December 11, 2026: go with the recommendation.** The alternative was OpenClaw with a hardening budget.
2. **Old repo: leave it public as the Hutch 1 archive; Hutch 2 in a new private repo under the same name pattern (hutch-app or hutch2, rename at launch).** DECIDED as recommended, December 11, 2026. Do not build in the old repo; its history is the from-scratch era.
3. **Quality gates: replaced and improved.** DECIDED by Kevin, December 11, 2026. The six evidence gates in section 7 replace the 90/95 scores.
4. **Dark flagship first.** DECIDED by Kevin, December 11, 2026. No light theme at launch; light is the first fast follow. UPDATED later on December 11, 2026, after Kevin reviewed Claude's Figma work: light mode is kept. The design tokens carry Dark and Light modes and light frames exist for the key screens; light ships as part of the product rather than as a follow-up. Coverage is partial in the current Figma file (light frames for the main chat, job chat with approval, connections, phone approval, tasks, job chat and all-set screens), so completing light coverage is design work tracked in the build plan's S2.1 card.
5. **First revenue: Relay at about $10 per month**, before bundled inference, because it needs no provider agreement and it is the feature nobody else ships. DECIDED as recommended, December 11, 2026.
6. **Command Code: plug-in only, no bundling until Langbase confirms resale in writing.** DECIDED as recommended, December 11, 2026.
7. **Trademark search in Phase 1, filing when the business is set up in Phase 3.** DECIDED as recommended, December 11, 2026; the search is cheap insurance against a forced rename after launch.

---

## Appendix: key facts relied on

- Old Hutch: github.com/K-Arthur/hutch (created October 7, 2026, last commit November 7, 2026), Python plus Tauri, MIT at the time, no published installer release.
- ZeroClaw: zeroclaw-labs/zeroclaw, dual MIT OR Apache-2.0, CLA, trademarked name and logo, Rust, supervised autonomy and signed tool receipts, ACP and MCP support, no native mobile app.
- OpenClaw: openclaw/openclaw, MIT, TypeScript, native companion apps, ClawHub, 2026 security incidents as cited.
- Hermes: NousResearch/hermes-agent, MIT with the OAuth notice, Python, Nous Portal $20/$100/$200.
- OpenCode Go: $10/$40 per month, teams $20 per member, validated for use inside Claude Code, Codex, Hermes, OpenClaw, Pi and Raycast (official docs, December 2026).
- Command Code pricing page (read December 10, 2026): Go $1, Teams $40, Provider API $15 per month; page changes often.
- Figma Professional (figma.com/pricing, December 10, 2026): Full seat $16 per month annual, Dev seat $12; MCP server included with per-tier call limits; Code Connect scope on Professional is disputed between sources.
- Antigravity: free tier with weekly quota; paid through Google AI Pro $19.99 and Ultra tiers; no published quota numbers.
- Claude Code: in Pro $20, Max $100, Ultra $200 per month, or API pay per token.
- Full sourcing, including the unresolved items (OpenClaw CLA and trademark documents not found; Command Code resale terms unstated; skills marketplace revenue unproven; ZeroClaw footprint claims vendor-only), is in the research report named at the top of this plan.
