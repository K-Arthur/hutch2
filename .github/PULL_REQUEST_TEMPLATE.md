## What this builds

<!-- The slice or change, and what is explicitly not touched. Work in this
repo follows AGENTS.md: one slice, one branch, one pull request. -->

## Built

## Verified

<!-- The failing test or reproduction first where behaviour changed, and
./scripts/check.sh run from the repo root. Paste the receipt ending. -->

```
./scripts/check.sh
...
ALL CHECKS PASSED
```

## Left

## Surprises

## Boundaries

- [ ] The change stays inside the slice card's write set.
- [ ] No new dependency, or every new dependency is named here with what it
      replaces (docs/dependencies.md updated).
- [ ] No file over 400 lines and no function over 60 lines without a note
      above.
- [ ] No secrets in code, logs, transcripts, or this pull request.
