export const SETTLE_WINDOW_MS = 45_000;

function round8(value) {
  return Math.round(Number(value) * 100_000_000) / 100_000_000;
}

function toMillis(value) {
  if (typeof value === "number") return value;
  const parsed = Date.parse(String(value ?? ""));
  return Number.isFinite(parsed) ? parsed : Number.NaN;
}

function exactResult(generations, generationRecords) {
  if (!Array.isArray(generations) || generations.length === 0) return null;
  if (!Array.isArray(generationRecords) || generationRecords.length === 0) return null;
  const complete = generations.every(
    (item) =>
      item?.generation_id &&
      item.pricing_available !== false &&
      Number.isFinite(Number(item.computed_usd)),
  );
  if (!complete) return null;
  const providerById = new Map(
    generationRecords
      .filter(
        (item) =>
          item?.generation_id &&
          item.provider_cost_usd !== null &&
          item.provider_cost_usd !== undefined &&
          Number.isFinite(Number(item.provider_cost_usd)),
      )
      .map((item) => [item.generation_id, Number(item.provider_cost_usd)]),
  );
  if (!generations.every((item) => providerById.has(item.generation_id))) return null;
  const hutch = round8(
    generations.reduce((sum, item) => sum + Number(item.computed_usd), 0),
  );
  const provider = round8(
    generations.reduce(
      (sum, item) => sum + Number(providerById.get(item.generation_id)),
      0,
    ),
  );
  const difference = round8(provider - hutch);
  return {
    status: difference === 0 ? "matched" : "mismatch",
    hutch_usd: hutch,
    provider_usd: provider,
    difference_usd: difference,
    settled_by: "exact_generations",
    settle_window_ms: 0,
    stable_for_ms: null,
  };
}

export function compareProviderUsage(input) {
  const windowMs = Number(input.settleWindowMs ?? SETTLE_WINDOW_MS);
  const exact = exactResult(input.hutchGenerations || [], input.generationRecords || []);
  if (exact) return exact;
  const now = toMillis(input.now);
  if (!Number.isFinite(now)) {
    return {
      status: "pending",
      hutch_usd: round8(input.hutchUsd ?? 0),
      provider_usd: null,
      difference_usd: null,
      reason: "No comparison clock was supplied.",
    };
  }
  const observations = (input.observations || [])
    .filter(
      (item) =>
        item &&
        Number.isFinite(Number(item.usage_usd)) &&
        Number.isFinite(Date.parse(String(item.observed_at ?? ""))),
    )
    .slice()
    .sort((left, right) => Date.parse(left.observed_at) - Date.parse(right.observed_at));
  const hutch = round8(input.hutchUsd ?? 0);
  if (observations.length === 0) {
    return {
      status: "pending",
      hutch_usd: hutch,
      provider_usd: null,
      difference_usd: null,
      reason: "Waiting for exact generation records or a provider usage figure.",
    };
  }
  const latest = observations[observations.length - 1];
  const provider = round8(latest.usage_usd);
  let stableSince = Date.parse(latest.observed_at);
  for (let index = observations.length - 2; index >= 0; index -= 1) {
    if (round8(observations[index].usage_usd) !== provider) break;
    stableSince = Date.parse(observations[index].observed_at);
  }
  const stableFor = Math.max(0, now - stableSince);
  if (stableFor < windowMs) {
    return {
      status: "pending",
      hutch_usd: hutch,
      provider_usd: provider,
      difference_usd: null,
      settled_by: null,
      stable_for_ms: stableFor,
      settle_window_ms: windowMs,
      reason: `The provider figure has been stable for ${Math.floor(stableFor / 1000)} s; it waits for a ${Math.round(windowMs / 1000)} s window.`,
    };
  }
  const difference = round8(provider - hutch);
  return {
    status: difference === 0 ? "matched" : "mismatch",
    hutch_usd: hutch,
    provider_usd: provider,
    difference_usd: difference,
    settled_by: "stable_window",
    stable_for_ms: stableFor,
    settle_window_ms: windowMs,
  };
}
