export const FIXTURE_NOTE =
  "Fixture data — not live. These records model provider usage and per-bot key limits. Live OpenRouter usage comparison is not wired in this build.";

export const FIXTURE_NOW = "2026-12-13T12:00:00Z";

export const RECONCILIATION_FIXTURES = [
  {
    id: "matched",
    label: "Settled matching pair (fixture)",
    fixture: true,
    expected: "matched",
    input: {
      hutch_usd: 0.00015904,
      hutchUsd: 0.00015904,
      observations: [
        {
          bot_id: "default",
          provider: "openrouter",
          key_ref: "keychain:hutch/openrouter/default",
          observed_at: "2026-12-13T11:58:20Z",
          usage_usd: 0.00015904,
        },
        {
          bot_id: "default",
          provider: "openrouter",
          key_ref: "keychain:hutch/openrouter/default",
          observed_at: "2026-12-13T11:59:00Z",
          usage_usd: 0.00015904,
        },
      ],
    },
  },
  {
    id: "mismatch",
    label: "Settled differing pair (fixture)",
    fixture: true,
    expected: "mismatch",
    input: {
      hutchUsd: 0.00015904,
      observations: [
        {
          bot_id: "default",
          provider: "openrouter",
          key_ref: "keychain:hutch/openrouter/default",
          observed_at: "2026-12-13T11:58:20Z",
          usage_usd: 0.00023511,
        },
        {
          bot_id: "default",
          provider: "openrouter",
          key_ref: "keychain:hutch/openrouter/default",
          observed_at: "2026-12-13T11:59:00Z",
          usage_usd: 0.00023511,
        },
      ],
    },
  },
  {
    id: "pending",
    label: "Unsettled provider figure (fixture)",
    fixture: true,
    expected: "pending",
    input: {
      hutchUsd: 0.00015904,
      observations: [
        {
          bot_id: "default",
          provider: "openrouter",
          key_ref: "keychain:hutch/openrouter/default",
          observed_at: "2026-12-13T11:59:20Z",
          usage_usd: 0.0001,
        },
        {
          bot_id: "default",
          provider: "openrouter",
          key_ref: "keychain:hutch/openrouter/default",
          observed_at: "2026-12-13T11:59:45Z",
          usage_usd: 0.00012345,
        },
      ],
    },
  },
];

export const EXACT_RECONCILIATION_FIXTURES = [
  {
    id: "exact-matched",
    label: "Exact generation records matching (fixture)",
    fixture: true,
    expected: "matched",
    input: {
      hutchUsd: 0.00015904,
      hutchGenerations: [
        { generation_id: "gen-fixture-1", computed_usd: 0.00015904, pricing_available: true },
      ],
      generationRecords: [{ generation_id: "gen-fixture-1", provider_cost_usd: 0.00015904 }],
      observations: [],
    },
  },
  {
    id: "exact-mismatch",
    label: "Exact generation records differing (fixture)",
    fixture: true,
    expected: "mismatch",
    input: {
      hutchUsd: 0.00049632,
      hutchGenerations: [
        { generation_id: "gen-fixture-2", computed_usd: 0.00024816, pricing_available: true },
        { generation_id: "gen-fixture-3", computed_usd: 0.00024816, pricing_available: true },
      ],
      generationRecords: [
        { generation_id: "gen-fixture-2", provider_cost_usd: 0.00024816 },
        { generation_id: "gen-fixture-3", provider_cost_usd: 0.0004 },
      ],
      observations: [],
    },
  },
];

export const KEY_LIMIT_FIXTURES = [
  {
    bot_id: "default",
    key_ref: "keychain:hutch/openrouter/default",
    provider_spend_limit_usd: 2,
    limit_enforced_by: "provider",
    hutch_cap_usd: 0.5,
    fixture: true,
  },
];
