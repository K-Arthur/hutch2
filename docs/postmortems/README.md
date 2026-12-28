# Postmortems

Hutch is built in the open, including the parts that went wrong. This folder holds short, plain records of real incidents and gaps found in review: what happened, what it cost, and what changed because of it.

The rules for an entry:

- Real events only, from the build record. Nothing invented, nothing polished into a success story.
- Three parts, always: what happened, what it cost, what changed.
- An entry can stay open. If the fix or the proof is still owed, the entry says so and names what is waiting.
- No credentials, keys, or private details. An entry about a credential incident describes the handling, never the value.

## Entries

- [2026-12-16: the FCM key was exposed in terminal output](2026-12-16-fcm-key-exposure.md). Status: open, rotation still owed.
- [2026-12-27: a client will attach to any daemon, with no version check](2026-12-27-attach-version-gap.md). Status: open, fix slice not yet slotted.
- [2026-12-28: the relay merged, and its live proofs are still owed](2026-12-28-relay-proofs-still-owed.md). Status: open, proofs are launch blockers.
