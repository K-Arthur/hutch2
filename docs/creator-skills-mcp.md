# Progressive Skills and lazy MCP runtime (AUTO_PHASE2)

This page documents the Phase 2 extensibility backbone from
`AUTONOMOUS_CREATOR_ADR.md` §3–§4: layered `SKILL.md` discovery with
progressive disclosure, and a lazy-supervised MCP client with curated GitHub
presets.

## Skills

### Discovery and portability

Skill folders are discovered from highest to lowest precedence:

1. workspace: `./.hutch/skills/<id>/` (or `HUTCH_SKILLS_WORKSPACE` root)
2. user: `~/.hutch/skills/<id>/`
3. app-data: `<app-data>/skills/<id>/` (ready-made installs and proposals)
4. built-in: embedded creator skills shipped by the daemon

A same-id folder in a higher root shadows lower roots. The loader enforces the
draft caps on every installed folder: at most 64 files, 512 KiB per file, 1 MiB
total, relative POSIX paths <= 200 chars with no `.git`, `..`, NUL, backslash or
absolute paths, and no symlinks anywhere in the tree. `SKILL.md` and
`skill.json` must be UTF-8; malformed or oversized folders fail atomically
(never partially loaded).

### `SKILL.md` frontmatter

```yaml
---
name: creator-social-publish
description: Prepare publish-ready metadata and a dry-run bundle.
when_to_use: A draft is finished and needs publishing metadata.
triggers: [publish, upload, youtube, instagram, tiktok]
required_mcps: [local-dry-run]
preferred_capabilities: [text]
autonomy_defaults:
  default: ask-before-publish
allowed-tools: studio_status, studio_platforms, studio_account_list
---
```

Lists accept inline `[a, b]`, comma/space separated values or `- item` block
lists. `autonomy_defaults` accepts inline JSON or an indented mapping. The
existing `allowed-tools`, `name` and `description` fields remain compatible.
Skill instructions never grant tools: actual authority remains the bot tool
list plus `PolicyGate`. Approval/publish/schedule/submit tools are never
declared by shipped skills.

### Progressive disclosure lifecycle

| Step | Surface | Loaded | Budget |
| --- | --- | --- | --- |
| Catalog | `GET /v1/skills`, `skills list`, stable prompt `[skills]` layer | Compact summary only: id, name, description, `when_to_use`, triggers, required MCPs, capabilities, digest, source, enabled, gate | <= 20 entries / 4 KiB, sorted, gated + granted + enabled only |
| Activate | `POST /v1/skills/{id}/activate`, `skills use`, agent-bridge `skill_use` | Full `SKILL.md` instructions after digest, first-use gate and bot grant checks | 1 body per turn, <= 3 bodies/run, 32 KiB instructions/run; cached by digest |
| Read | `POST /v1/skills/{id}/read`, `skills read`, agent-bridge `skill_read` | One `references/` or `assets/` text file | <= 32 KiB/read, 4 reads/turn, 64 KiB/run; explicit truncation marker; binary refused with hash |
| Script | `skill.<id>.<script>` | No source injected; manifest metadata only | Through `ToolHost` + `PolicyGate`; first-use gate checked |

A changed file changes the digest and re-arms the first-use gate; activation and
scripts refuse until the person re-accepts. The loader hashes files sequentially
and keeps metadata only; reference/script contents are read on demand.

### Lifecycle controls

- `POST /v1/skills/reload`, `skills reload`, Desktop `skills_reload`, TUI `/skills reload`
  re-scan and validate every root and clear in-memory activation sessions.
- `POST /v1/skills/{id}/enable` / `disable`, `skills enable|disable`,
  Desktop `skill_set_enabled`, TUI `/skills enable|disable <id>` persist state
  in `<app-data>/skills/state.json` without deleting the folder.
- `GET /v1/skills/{id}`, `skills show`, Desktop `skill_get`, TUI `/skills show <id>`
  inspect full instructions and every folder file (read on demand).
- Desktop Tauri commands: `skills_list`, `skill_get`, `skill_pass_gate`,
  `skills_reload`, `skill_set_enabled`, `skill_activate`, `skill_read_reference`.
- TUI: `/skills [list|reload|enable ID|disable ID|show ID|use ID|read ID PATH]`.

## MCP runtime

### Config (`<app-data>/mcp/servers/<name>.json`)

Presets are metadata, not running processes. Optional fields extend schema
`1.0.0`:

- `transport`: `stdio` | `streamable_http` | `sse`; HTTP transports require
  `url` (loopback by default; non-loopback requires `allow_remote: true` and
  `https`; private-network addresses also need `allow_private_network: true`).
  Admission, pinning and the rest of the connector lifecycle are in
  [extensions/connectors.md](extensions/connectors.md).
- `source` / `version` / `sha256` / `license` / `preset` metadata pins.
- `launch: "on_demand"`, `idle_timeout_s` (120 default), `connect_timeout_s`
  (10), `tool_timeout_s` (30), `max_output_bytes` (1 MiB).
- `content: {images: true, audio: true}` result normalization policy.
- `env_refs` / `header_refs` map names to credential references
  (`env:NAME` or `keychain:hutch/mcp/<slot>`), and optional `oauth_ref` (sent
  as `Authorization: Bearer ...` on HTTP transports). Raw `env` remains for
  non-secret values only; config JSON output never includes values.
- `permission_tier` and per-tool `tool_tiers` (alias `permission_tiers`):
  `auto_allow_read` (class read), `auto_allow_workspace_write` (class write),
  `require_approval_external_publish` (class send, always parks for approval).
- Existing `allowlist`, `tool_classes`, `prices` remain enforced.

### Supervision and zero idle overhead

No server starts at daemon boot. `McpRegistry` starts one process/session on
the first tool/schema request (single-flight inside the slot lock), caches
`tools/list` keyed by the config file digest, runs one condvar reaper thread per
active server (no polling, no thread when idle), and idle-reaps after
`idle_timeout_s` while retaining schema cache and scrubbed log tail. Timeout,
per-server cancel (`close_server`), daemon shutdown and `Drop` close the connection and
kill the stdio process group. Schemas/status are available at
`GET /v1/mcp/servers`, `GET /v1/mcp/servers/{name}/tools`, and
`GET /v1/mcp/servers/{name}/logs`.

### Secrets and logs

Credentials resolve at spawn time through the allowlisted
`mcp_credential.*` operations (file/keychain/env backends). Every stderr line
and result text passes a redactor combining those resolved values with
`SecretScrubber`; raw stderr lines never enter the bounded log ring. Config
`to_json()` omits raw env values and the desktop fallback listing redacts them.

### Multimodal results and artifacts

MCP `content` items normalize into Phase 1 blocks:

- `text` -> text block
- `image` / image resource blob -> validated `ContentBlock::Image` (MIME allowlist,
  dimension/byte/count caps, JPEG EXIF strip) plus artifact file
- `audio` / audio resource blob -> saved artifact + explicit text reference
- other resource blobs -> saved artifact + explicit text reference
- unknown/unsupported items -> explicit notice, never silently dropped

Binary artifacts are written under
`<workspace>/.hutch/artifacts/mcp/<server>/<sha256>.<ext>` with a relative
reference in the text output. Disabled content (`content.images/audio=false`)
is still reported with an explicit notice/reference.

### Curated presets and built-in fallback

`hutch-daemon mcp presets` / `GET /v1/mcp/presets` lists:

- media: `ffmpeg-skill` (core 12), `makemyclip-editor`, `mcp-video-analyzer`
- publishing: `yutu` (YouTube), `ig-mcp` (Instagram), `tiktok-agent-publisher`
- optional generative: `mcp-image`, `minimax-mcp`
- zero-auth built-in: `local-dry-run` (`export_bundle`, `dry_run_publish`)

`hutch-daemon mcp install --preset <id> [--server NAME] [--force]` or
`POST /v1/mcp/presets/{id}/install` writes a validated config only; it never
spawns the server or runs a package manager. Every publish tool is tiered
`require_approval_external_publish`. The `local-dry-run` preset runs
`hutch-daemon mcp-local` locally with no accounts: `export_bundle` writes a
JSON bundle under `<workspace>/.hutch/exports/` and `dry_run_publish` returns a
zero-network receipt; it never posts anywhere.

## Verification

Integration tests cover layered discovery + on-demand activation/budgets
(`daemon/tests/skills_progressive.rs`, `skills_routes.rs`), lazy MCP spawn ->
image/audio/resource artifacts -> idle reap/shutdown cleanup and secret
redaction (`mcp_lazy.rs`), Streamable HTTP + SSE credentials (`mcp_http.rs`),
permission-tier approval/deny (`mcp_lazy.rs`), preset installation and built-in
dry-run (`mcp_presets.rs`), and idle healthz/boot/no-spawn (`mcp_idle_boot.rs`).
