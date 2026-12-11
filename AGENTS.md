# AGENTS.md: Hutch 2 working contract

Read this before touching the tree. It restates the rules in
[BUILD-PLAN.md](BUILD-PLAN.md) sections 1 and 9; the plan wins on any conflict.

## Every session

1. Read the slice card, this file, and the slice's acceptance list.
2. State back what you are building and what you are not touching.
3. Record local HEAD versus remote HEAD before building. Never build on a stale
   tree.
4. Work on `agent/<slice-id>-<slug>`. One slice, one branch, one pull request.
5. Write the failing test or reproduction first when behaviour changes.
6. Run `./scripts/check.sh` and paste the receipt into the pull request.
7. The builder never merges and never reviews its own work.
8. End with a handoff note in the pull request: built, verified, left, surprises.

## Hard limits

- No file over 400 lines without a note in the PR; no function over 60 lines.
- No new dependency without naming it in the PR and saying what it replaces.
  `docs/dependencies.md` is the approved list and `scripts/check_deps.py`
  enforces it.
- No silent fallbacks, swallowed errors, or TODO/FIXME left in merged code.
- State changes go through the policy layer once it exists. UI never calls a
  provider, tool, or daemon internals directly.
- Every user-visible count, cost, or status is computed from the transcript
  store, never cached separately.

## Checks

`./scripts/check.sh` is the gate. It runs format, lint, typecheck, unit tests,
the file/function limits, and the dependency manifest. GitHub Actions runs the
same script. Until the Actions minutes cap lifts in January 2027, the local
receipt is the gate.

## Secrets

Provider keys and tokens live in the OS keychain or the process environment.
They never enter a file in this repository, a log, a transcript, an issue, or a
pull request. ZeroClaw may keep its own encrypted credential store outside the
repository; Hutch code must not.

## Scope discipline

The slice card's write set is a hard boundary. Touching anything outside it
means stop and re-brief. Scaffold and spike work may create layout, checks, and
notes; it may not create product features.
