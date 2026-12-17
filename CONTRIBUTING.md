# Contributing to Hutch

Thanks for looking. Hutch is built in the open, and the plan documents in
this repo ([BUILD-PLAN.md](BUILD-PLAN.md) and
[HUTCH-REBOOT-PLAN.md](HUTCH-REBOOT-PLAN.md)) are the real record of what
is being built and why. Reading the relevant slice card before starting
work will save you building something that is already planned differently.

## Before you start

- For a bug or a small fix, open an issue or go straight to a pull request.
- For anything larger, open an issue first so the approach can be agreed
  before you spend time on it. Work is organised as slices with named
  write sets, and a change that overlaps an in-flight slice will have to
  wait or be reshaped.
- The working contract for agent-assisted sessions is [AGENTS.md](AGENTS.md).
  It applies to human contributors too where it describes the codebase
  rules.

## Ground rules

- `./scripts/check.sh` must pass in full on your branch. Put the receipt in
  the pull request.
- No new third-party dependency without naming it in
  [docs/dependencies.md](docs/dependencies.md) with what it replaces, and
  getting that agreed in the issue or pull request first. The dependency
  count is kept deliberately small.
- Keys and credentials never enter the repo, a log, or a pull request.
  Hutch reads credentials by reference from the OS keychain; keep it that
  way.
- Private chats save nothing but cost, and no standing rule ever covers
  paying, signing, deleting, or a new send. A change that weakens either
  rule will not be merged.
- The maintainer reviews and merges every pull request.

## Licence

By contributing, you agree that your contribution is licensed under the
Apache-2.0 licence that covers this project. See [LICENSE](LICENSE).
