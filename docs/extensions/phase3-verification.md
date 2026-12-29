# Phase 3 verification: skills discovery, catalog and lifecycle

Branch `agent/ext-p3-skills`, built on `agent/ext-p2-connectors` (PR #115),
which sits on `agent/ext-p0-adr` (PR #114) and the agents, bots and
conversations stack. Checked on December 27, 2026, on Linux x86_64 in a cloud
container.

## What changed, by commit

| Commit | Change |
|---|---|
| `1ce166a` | A stdio MCP server is stopped with its whole process group (`kill -s KILL -- -pid`) |
| `5d2ae49` | Scripts run as at least `execute`, need an allowed interpreter, start from a cleared environment, stop after 120 s with everything they started, and keep at most 1 MiB of output; frontmatter block scalars and `permissions` |
| `cca2016` | Managed installs from a pinned git commit (`source`, `audit`, `install`, `review`, `managed`, `managed_ops`, `journal`, `diff`, `browse`), routes in `channel/skills_manage.rs`, discovery skips names that are not skill ids |
| docs commit | C1 `1.13.0`, `docs/extensions/skills.md`, this report, `SKILL_MANAGED_VERSION` |

## Bugs this phase fixes, with the test that showed each on the base branch

| Bug on the base branch | Test | Result before | Result after |
|---|---|---|---|
| Stopping a stdio server left the programs it started running | `mcp::process::group_tests` | failed: the grandchild was still alive | passes |
| A skill could declare its script `read` and skip the approval for running code | `skills::parse` tests on `class_floor` | new rule; the old code kept the declared class | passes |
| A skill script inherited the daemon's whole environment and had no time limit | `skills::script_exec` tests | new runner | passes |
| A folder under `skills/` whose name is not a skill id (such as `.hutch`) made the whole skill list fail | `skills_manage_routes` | failed: `GET /v1/skills` answered an error | passes |
| `description: >-` with indented lines was read as `>-` | `skills::frontmatter` tests | not run on the old code; the old parser returned the indicator as the value | passes |

## Regression tests (run by `scripts/check.sh`)

- Unit, in the daemon library: `skills::frontmatter`, `skills::parse`,
  `skills::script_exec`, `skills::audit`, `skills::diff`, `skills::journal`,
  `skills::install` (5, against a local git repository made in the test),
  `mcp::process::group_tests`.
- Integration: `skills_manage_routes` (stage, review, commit, `not_managed`,
  disabled after install, list, remove, over the daemon API with a local git
  repository). The existing `skills_task`, `skills_loader`, `skills_routes`,
  `skills_progressive`, `skills_view`, `skill_proposals`, `mcp` and `mcp_lazy`
  tests still pass.

## The check receipt

Run the same way as phase 2: the four Tauri crates and `hutch-voice` excluded
from the cargo steps (no GTK, WebKit or ALSA here), tests with
`--no-fail-fast`.

```
commit: fd8c338 (same code as the docs commit; only the two report files changed after)
rust: rustc 1.96.0 (ac68faa20 2026-05-25)
== format ==        ok
== lint ==          ok (clippy -D warnings)
== typecheck ==     ok
== unit tests ==    1580 passed, 17 failed
== size limits ==   OK 2177 files checked
== dependency manifest == OK 19 third-party dependencies declared
== contract versions ==   OK contract and config versions are aligned
== performance harness == OK performance fixture harness
```

The 17 failures are the same environmental set as phase 2 and the base
commit: 4 need the OS keychain (`secret-tool` is not installed) and 13 in
`media` need the pinned FFmpeg n9.1.

`scripts/check_contracts.py` was not run, for the same reason as phase 2
(`openapi-spec-validator` is not installed). The five new C1 schemas were
checked against the JSON Schema 2020-12 metaschema, every `$ref` resolves, and
no two paths are the same route.

## Acceptance tests against real services

| Acceptance test | Status | Notes |
|---|---|---|
| Catalog, stage, install, update with a diff, roll back, recover after a crash and remove, against the real `zeroclaw-labs/zeroclaw-skills` repository over https | PASSED | `tests/skills_live_zeroclaw.rs`, run with `--ignored`; installed `web-researcher` at `f2a8a6d`, updated to `20e92e0` with a non-empty diff, rolled back, undid a change stopped after its first move, removed. 4.08 s and 3.46 s on two runs. `sql-executor` staged with `requested_permissions: shell_exec` shown and granting nothing |
| ClawHub packages | NOT VERIFIED | Not built: they are zip archives and no zip reader is approved; archives are refused |
| A private repository that needs credentials | NOT VERIFIED | Refused by design: git never prompts and no credential helper runs |
| Windows paths and renames | NOT VERIFIED | Linux only |
| A machine without git | NOT VERIFIED | The error path is unit-tested; git is installed here |
| Running a downloaded skill's script end to end through the first-use gate | NOT VERIFIED | Running outside code needs Kevin's yes; script runs are tested with scripts written in the test |
| Desktop and TUI | NOT VERIFIED | No frontend work in this phase, by the spec |

## Not built in this phase

- A default catalog (ADR open question 2): Hutch lists only a source the
  person names.
- Signature checks on skill sources; every outside skill is `unverified`.
