# C2: Policy decision contract (v1.4)

Status: v1.3, additive amendment of the Phase 1 v1 pack. Machine shape: [c2-policy-decision.json](./c2-policy-decision.json).
Owner: Lane A. Consumers: policy engine (S1.5), approvals service (S1.6), daemon,
scheduler, channel surfaces, test clients.

## What this contract is

C2 is the shape of one policy check. The caller proposes an action; the policy
layer returns exactly one decision: `allow`, `deny`, or `park`. Every decision
carries a reason code from an enumerated list. No caller may invent a decision,
and no reason code may be added outside a contract change.

The policy layer is the only place a state change is authorised. A UI, a bot, a
skill or a provider adapter may propose; it may not decide. The decision is
recorded against the run, and a parked decision becomes the approval object C1
serves.

## Why JSON Schema

C2 is a data shape, not a transport. JSON Schema 2020-12 lets the Rust policy
engine and the TypeScript clients validate the same file, keeps the reason-code
enum closed and reviewable, and has no YAML parsing ambiguity.

## Input

A request has three parts:

- **Proposed action.** `class`, `tool`, `target`, `intent`, a content summary, any
  recipients or attachments, the amount for a pay action, and whether the action
  is reversible. The class is the policy vocabulary: `read`, `write`, `send`,
  `pay`, `sign`, `delete`, `network`, `execute`, `install`, `configure`, `other`.
- **Actor.** A user, bot, scheduler, channel or relay, with its id and, for a
  bot, the permission profile it runs under. The actor is the thing that would
  cause the action; it is never inferred from the tool name.
- **Context.** Run id, backend session id, workspace, provider, model, cost so
  far, day spend, spend by action class, the active standing rule if any, the
  thread for a send, and the policy version. Day and class spend are
  Hutch-computed when supplied: a `budget.tick` counts toward the class of the
  most recent `approval.requested` in that run, and a tick with no preceding
  request is class `other`. A missing or unknown figure is unknown, never zero.
  Missing context is not filled with a default: the request is invalid and the
  decision is `deny` / `denied_invalid_request`.

The action's `target` is a typed value (path, URL, app, domain, recipient,
command or other), not a display string. The policy engine matches on the typed
value; the display string is for the approval card only.

## Output

| Decision | Meaning | What follows |
|---|---|---|
| `allow` | the action may run | the caller executes and records the receipt |
| `deny` | the action must not run | the caller stops the action and records the denial |
| `park` | the action waits for a person | the approvals service creates an approval and the run waits |

A decision also carries the reason code, a human explanation, the matched rule,
the policy version, and for a park the approval options and expiry. It carries
the effective permission tier when a profile applied. The decision id is unique
and is referenced by the approval and the transcript receipt.

The decision is fail-closed. If the policy layer cannot evaluate a request, it
returns `deny` with `denied_policy_unavailable` for consequential classes and
`park` with `park_policy_unavailable` for reads that cannot be decided. It never
returns `allow` by default.

## Reason codes

The list is part of the contract. The prose groups them; the schema carries the
closed enum.

- **Allow:** `allowed_by_permission_profile`, `allowed_by_standing_rule`,
  `allowed_by_allowlist`, `allowed_read_only`, `allowed_within_cap`.
- **Park:** `park_new_consequential_action`, `park_outside_standing_scope`,
  `park_scope_mismatch`, `park_cost_unknown`, `park_intent_mismatch`,
  `park_requires_user_choice`, `park_policy_unavailable`.
- **Deny:** `denied_barred_class`, `denied_permission_tier`,
  `denied_cap_exceeded`, `denied_standing_rule_expired`,
  `denied_standing_rule_exhausted`, `denied_standing_rule_revoked`,
  `denied_outside_workspace`, `denied_unknown_cost`, `denied_policy_unavailable`,
  `denied_invalid_request`, `denied_send_not_reply`,
  `denied_attachment_in_reply`.

This is the set the S1.5 engine emits; the v1.1 amendment ratifies it rather
than widening it. Four situations are easy to misread, so the mapping is part of
the contract:

| Situation | Code |
|---|---|
| a read, host, app or command misses the allowlist | `denied_outside_workspace` |
| a write target lies outside the workspace | `park_new_consequential_action` (outside writes park for approval) |
| a consequential action matches no rule and does not fail closed | `park_new_consequential_action` |
| a cap cannot be evaluated because spend is unknown | `park_cost_unknown` |
| a pay action has no known amount | `denied_unknown_cost` |

Adding, renaming or removing a code is a contract change: PR note, version bump
and the board told. A caller may not treat an unknown code as allow; an unknown
code is an error, because it means the caller and the policy layer disagree
about the contract.

## Standing rules

`approve_class` (the approval decision "always allow this class") creates a
standing rule. It is deliberately narrow:

- **Scope.** One app, path, domain, sender, action class, bot or run. A rule
  never applies across scopes because the user clicked once in another context.
- **Expiry.** Every rule has an `expires_at`. There is no eternal rule in v1.
- **Use counter.** Every rule has `max_uses` and `uses_used`. A rule that reaches
  its counter becomes `exhausted` and stops allowing.
- **Edit and revoke.** Rules are listed, editable and revocable. Revocation takes
  effect on the next decision.
- **Barred classes.** In v1 no standing rule may authorise `pay`, `sign` or
  `delete` at all. No standing rule may authorise a new `send` either. The one
  send exception is a reply inside a thread the user already sent in or approved,
  with the same recipients and no attachment. The schema encodes it as a
  required `send_exception` on a `send` rule; it is not a general send rule.

A scripted attempt to create a standing rule for a barred class is refused with
`denied_barred_class` and leaves no rule behind. This is the S1.6 acceptance
check, and C2 is where the bar lives.

## Permission profiles

A specialist or bot may carry a permission profile with four tiers:

| Tier | Meaning |
|---|---|
| `reads_freely` | read-only actions in the profile's declared scope need no approval |
| `writes_with_approval` | writes park unless a valid standing rule covers them |
| `always_parked` | every action in this list parks, even if an allowlist would allow it |
| `never_allowed` | the action is denied; no approval option can override it |

The four tiers are disjoint and must cover every action class. A profile that
places one class in two tiers, or leaves a class uncovered, is malformed and
fails closed: the engine returns `deny` with `denied_policy_unavailable`, even
for a read. There is no default tier and no silent widening.

The profile can only narrow what the global policy allows. The effective
decision is the intersection of the profile and policy, never the union: a
profile's `reads_freely` cannot add a domain the global policy blocks, and its
`writes_with_approval` cannot turn a barred class into an allowed one. The schema
fixes `narrows_only: true`; the policy engine enforces it in code.

The profile is shown in plain language before a specialist or skill is added.
The runtime enforces it; a SKILL.md `allowed-tools` field is a declaration, not a
grant, and C2 never treats it as one.

## Cost and caps

The request carries cost `known`, `basis`, and `amount_usd` when known. A model
with no price is unknown-cost, never zero-cost: ZeroClaw's own ledger priced a
real run at `$0.00` with every token unpriced (S0.4). Spend caps are enforced on costs Hutch
computes itself (C3's budget ticks), and an unknown-cost action that would cross
a cap parks rather than being admitted for free. A provider's reported figure is
evidence for reconciliation, not the basis for an allow.

## Receipts

Every decision is recorded: an allow and a deny produce a receipt, and a park
produces the approval that C1 serves. The receipt joins the action to its
decision by run and sequence; it does not assume an approval id equals a tool
call id (S0.4). The decision shape includes a `receipt` block so the caller can
report whether the record landed, without inventing a second decision shape.

## Intent checker fields

An optional `intent` object on `PolicyDecision` carries what the S1.13 checker
returned when it ran or was consulted: `vote` (`allow`, `flag` or
`unavailable`), `reason`, `configured`, `checker_provider`, `checker_model`,
`acting_provider` and `acting_model`. It is additive and nullable; records
written before v1.3 remain valid without it. The shipped daemon currently
records the checker in `hutch:intent` unmapped records; folding the same fields
into `policy.decision` is a named follow-up. An approval of a flagged item
records `intent_override: true` on C3's `approval.decided` payload.

## Computer approvals and `allow_run`

A computer use step that parks for a person is still a C2 `park` decision
with the same reason codes, typed target and expiry. Its approval requirement
may also offer `allow_run` beside `approve_once` and `deny`: a person choosing
it allows the same class on that one site until that run ends. It is never a
standing rule, is never offered for a send, pay, sign or delete action, and is
not available in a private run. The policy decision stays class-only; the
daemon's approval record (C1/C3) carries the computer kind, target and redacted
screenshot artifact.

## Change rules

C2 is versioned `1.4.0`. The v1.1 amendment added optional `day_spend` and
`spend_by_class` to the context and wrote down the tier-coverage rule; both are
additive. The v1.2 amendment reconciles prose with the schema and makes the
`send_exception` requirement on a `send` `StandingRule` explicit in the schema
(matching the prose and shipped S1.6 rule validation); no reason code, action
class, tier or `narrows_only` changes. The v1.3 amendment corrects the prose
and invariant for outside-workspace writes (they park rather than deny) and
adds the optional `intent` object. The v1.4 amendment adds the optional
`allow_run` approval option for run-scoped computer site grants; no reason
code, action class, tier or `narrows_only` changes. A further change needs a PR note, a
version bump and the board told. The reason-code enum, the barred classes, the
four tiers and `narrows_only` are the parts a client may rely on; widening any of
them is a major change, not a patch.
