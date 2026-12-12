# S0.4 replay fixture

Provenance: `transcript.c3.jsonl` and `transcript.reconciliation.json` are
copied verbatim from the S0.4 spike artifact at
`~/.cache/hutch-spike/s0.4/run-20261211T131523Z-3149405/`. The run is recorded in
`docs/spike/S0.4-budget-transcript.md`.

`transcript.c3.jsonl` holds the 35 ordered records exactly as the S0.4 parser
emitted them: 16 event records and 19 explicit unmapped records. The store replay
does not modify this file.

`context.json` carries the run-level facts the prototype record did not hold:
the ACP session, backend, bot, provider, model and routing; the Sail Research
endpoint rate sheet that reproduces the provider's settled figure; the settled
provider figure; and the expected counts and totals. The endpoint is the one S0.4
matched arithmetically; ZeroClaw did not expose which endpoint served the call.
