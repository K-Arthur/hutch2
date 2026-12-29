# Audit: agents, bots and conversations

Adversarial production-readiness audit of the C1 agents, bots, bot packages
and conversations surfaces. It ran against the real `hutch-daemon` release
binary, the real pinned ZeroClaw 0.9.0 engine and the configured `opencode-go`
provider (`muse-ember-1.1`), using isolated app-data folders under
`/tmp/opencode/hutch-audit-b-*` and `hutch-audit-c-*`. No fixture store,
fake bot or mocked provider was used for the live checks.

## Fixed in this audit

- **Run metadata and prompt layers.** `run.started` now reports the resolved
  provider and model rather than CLI defaults; a proxied call carries the
  agent's Hutch persona, its memory (never for a private run) and its skills
  in a stable system layer. Covered by `acp_proxy` and `acp_proxy_layers`.
- **Engine reload.** A change to delegates, model or the rendered agent set
  reloads the ZeroClaw engine; covered by `agents_delegates`.
- **Restart recovery.** Runs left started without an end are marked
  `interrupted` and their conversation turn ends with `error`; covered by
  `conversations_routes` and verified live across a daemon restart.
- **Cancelled turns.** A cancelled run no longer posts the internal
  `[turn cancelled via client]` text as an agent message.
- **Bot packages.** Empty `DELETE` bodies are accepted; updates apply the new
  entry conversation preset; templates that return in a later version are
  restored; removing and reinstalling a package restores its archived agents
  and entry conversation without taking over a user's agent with the same id;
  skill tools are parsed and validated; duplicate delegates/roster entries and
  malformed skill ids are refused; a failed apply restores changed agents.
- **Conversation bounds.** Titles are 1–200 bytes; the queue limit is enforced
  for every turn path; keyed creation is serialized; imports retry partial
  chats; message pagination has no trailing empty page.
- **Idempotency concurrency.** Same-key concurrent requests for conversations,
  agents, bots and bot packages are serialized so one key produces one
  mutation. Eight concurrent same-key posts now return one message id.
- **Policy fail-closed.** An unknown non-default agent scope gets no tools
  rather than falling back to a wider scope; bot memory load validates ids.
- **Desktop conversation bindings.** Load more updates its cursor and live
  participant/conversation changes refresh the route.

## Live checks that passed

- Agent CRUD, clone, archive/restore; archived agents refuse new conversations.
- Bot package export → review → install → update → remove → reinstall, with
  entry conversation title/roster/mention rule and restored agents verified.
- Direct and group conversations, multi-agent mention turns, handoff carrying
  only declared items, cancel mid-stream, history across daemon restart.
- Provider failure: missing key and a refused connection both end the run as
  `failed` with `turn.ended` error, no fake agent message, and the daemon keeps
  serving other agents.
- Tools: `file_read` inside the agent workspace returns the file; a read
  outside the workspace is refused by the engine's workspace boundary.
- Input edges: missing auth 401, unknown fields 400, malformed JSON 400,
  oversized message 413, >1 MB body refused, archived agent 409.
- Prompt-injection boundary: group and job turns keep the person's message as
  stated intent; agent words and handed-over items never become intent.

## Performance (machine load average 26–31 during sampling)

- Live provider turn (`muse-ember-1.1`): warm TTFT median ~1.27 s (1.0–1.3 s),
  end-to-end median ~1.32 s; first turn after session start ~5.1 s. A 596-char
  reply took 4.44 s end to end (~134 chars/s).
- `POST /v1/conversations/{id}/messages` to 202: median 2.4–7.5 ms, p95 3.9 ms.
- `GET /v1/conversations?limit=50` p95 ~9.8 ms; `GET /v1/agents` p95 ~12.8 ms;
  `GET /v1/bots` p95 ~5.7 ms.
- 20,000-record fixture (`scripts/perf/conversations_budget.py`): list p95
  11.2 ms (budget 60), post p95 9.5 ms (budget 50), startup p95 911 ms
  (budget 200) while the host was saturated; startup needs re-measuring on an
  idle machine before treating it as a regression.

## Limitations and open findings

- **Outside-workspace attachments.** The desktop `allow_attachment` command
  records the file in desktop `attachments.json` and passes its path in the
  prompt, but does not add a policy path allowlist or copy it into the agent
  workspace. The engine's workspace boundary still refuses the read (verified
  live). Fixing this needs a desktop Rust change plus a desktop build, which
  this audit did not run.
- The desktop Tauri crate was not compiled here; only the web test suite (487
  tests) was run. Provider fallback across models is covered by the existing
  `provider_fallback` integration tests, not a live mock-free fallback run.
- The host was too loaded for a clean performance baseline; timings above are
  observations under contention.
