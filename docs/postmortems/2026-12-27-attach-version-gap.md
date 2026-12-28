# 2026-12-27: a client will attach to any daemon, with no version check

## What happened

Hutch runs one daemon per data folder, and its clients (desktop, terminal, phone) attach to the daemon already running instead of starting a second one. A review of the attach path on December 27, 2026, confirmed from the code that the record a client reads before attaching carries exactly four fields: process id, role, port, and a shareable flag. Nothing in the record, and nothing in the attach path, checks the daemon's version or protocol.

That means a client will happily attach to a daemon left running from a different Hutch build, as long as it answers with the shared token. The two sides then speak whatever protocol versions they each happen to be, with no warning to anyone.

## What it cost

Nothing in the field yet. This was found in review, not in an incident, and it is recorded here because that is when it was confirmed, not when it first hurt someone. The risk it carries is real, though: after an upgrade, a stale daemon from the previous build can keep serving, and the first symptom would be behaviour nobody can reproduce on a current build.

## What changed

- The gap is recorded on the project board as a carried fix item, confirmed by reading the attach record code directly rather than from a summary.
- The fix shape is small and known: carry a daemon version and protocol version in the record, and refuse or warn at attach when they do not match the client. It is one slice whenever it is slotted.

## Status

Open. The fix slice has not been scheduled yet; the decision to slot it sits with the maintainer.
