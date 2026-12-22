# Hutch

Hutch is a local-first assistant that runs on your own machine. It can act
for you, and it asks before anything consequential: sending, paying,
deleting and signing are never covered by a standing rule. Private chats
save nothing but their cost. Your data stays on your device unless you
choose a cloud model, and then Hutch tells you plainly which provider sees
the chat.

Hutch is open source under the Apache-2.0 licence. See [LICENSE](LICENSE).

## Status

Hutch is in active development and has no public release or installers yet.
What is built and merged today:

- The local daemon: supervision, run lifecycle, transcript store, policy
  (allow, deny, or park for approval), approvals, bots and memory, skills
  and MCP hosting, routines and watchers, private run mode, and context
  management for long runs.
- A desktop client (Tauri) and a terminal client with the same surfaces:
  Feed, Activity, Assistants, Routines and Files.
- The start of the phone companion: a push path from the daemon, QR pairing
  with a short-lived single-use code, Ed25519-signed phone approvals that the
  daemon verifies, unpairing, and an Android proof app. The full mobile shell
  is next. The push-only relay forwarder is built: a stateless content-free
  wake path through FCM/APNs while direct connections carry the data path.
  Accounts and Relay + Sync subscriptions live in `accounts/` (Stripe test-mode
  checkout, signed webhook entitlement, encrypted sync blobs) and the desktop
  Settings > Relay and sharing surface renders the active and lapsed states.

The build order and every slice card live in [BUILD-PLAN.md](BUILD-PLAN.md).
The product direction lives in [HUTCH-REBOOT-PLAN.md](HUTCH-REBOOT-PLAN.md).
Both are working documents, kept in the open on purpose.

## Layout

- `daemon/` is the local daemon core and the C1 client API.
- `policy/` is the policy layer: allow, deny, or park, with reason codes.
- `clients/` holds the desktop, terminal and mobile clients. They speak
  only the C1 client API.
- `contracts/` holds the C1 to C5 contracts between the parts.
- `relay/` is the push-only relay forwarder (stateless endpoint sealing, FCM/APNs forwarding) and `push-crypto/` holds the shared RFC 8291 payload code.
- `accounts/` is the web-side account, Stripe test-mode checkout, entitlement webhook and opaque encrypted-sync service (S4.2).
- `docs/` holds product docs, including the dependency list and performance baselines.
- `scripts/perf/` holds the deterministic fixture generator and load-gated
  performance measurement harness; see its [README](scripts/perf/README.md).

## Building from source

There are no installers yet, so building from source is the only way to run
Hutch today. You need a Rust toolchain.

Desktop client:

```sh
cargo run -p hutch-desktop --bin hutch-desktop --release
```

Terminal client (build the daemon first; the TUI starts it):

```sh
cargo build -p hutch-daemon
cargo run -p hutch-tui
```

## Checks

Run the full local suite from the repo root:

```sh
./scripts/check.sh
```

It runs format, lint, typecheck, unit tests, the file and function size
limits, and the dependency manifest, then prints the receipt ending
`ALL CHECKS PASSED`.

Every third-party dependency must be named in
[docs/dependencies.md](docs/dependencies.md) with what it replaces before a
pull request can land. The dependency count is kept deliberately small.

## Contributing

Issues and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md)
first; it is short. For anything security-sensitive, see
[SECURITY.md](SECURITY.md) instead of opening a public issue.
