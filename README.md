# Hutch 2

Private build repo for Hutch 2. The Hutch 1 archive remains at
<https://github.com/K-Arthur/hutch>.

The build order and every slice card live in [BUILD-PLAN.md](BUILD-PLAN.md).
The product direction lives in [HUTCH-REBOOT-PLAN.md](HUTCH-REBOOT-PLAN.md).
The working contract for agent sessions is [AGENTS.md](AGENTS.md).

## Layout

- `daemon/` — the local daemon core: supervision, run lifecycle, transcript
  store, and the C1 client API.
- `policy/` — the policy layer: allow, deny, or park with C2 reason codes.
- `clients/` — desktop and mobile shells, speaking only the C1 client API.
- `contracts/` — the C1–C5 contracts. S1.2 fills this directory.
- `docs/` — product docs. The Phase 0 record stays under `docs/spike/`.

## Checks

Run the full local suite from the repo root:

```sh
./scripts/check.sh
```

It runs format, lint, typecheck, unit tests, the 400-line file and 60-line
function limits, and the dependency manifest, then prints the receipt ending
`ALL CHECKS PASSED`. GitHub Actions runs the same script.

Local checks are the gate until January 1, 2027: Actions minutes are capped
until then, so the workflow can show a red job with zero steps. That is the cap,
not a check failure.

Every third-party dependency must be named in
[docs/dependencies.md](docs/dependencies.md) with what it replaces before a pull
request can land.

This tree is scaffold and Phase 0 evidence only; no product code is present.
