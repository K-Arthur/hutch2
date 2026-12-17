use crate::json::Json;

pub const PICO_PER_USD: f64 = 1_000_000_000_000.0;

pub fn usd_to_pico(value: f64) -> i64 {
    (value * PICO_PER_USD).round() as i64
}

pub fn pico_to_usd(value: i64) -> f64 {
    value as f64 / PICO_PER_USD
}

pub fn rounded_usd(value: f64) -> f64 {
    (value * 100_000_000.0).round() / 100_000_000.0
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnitPrices {
    pub prompt: f64,
    pub completion: f64,
    pub cache_read: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reconciliation {
    Pending,
    Matched,
    Mismatch,
    Unavailable,
}

impl Reconciliation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Matched => "matched",
            Self::Mismatch => "mismatch",
            Self::Unavailable => "unavailable",
        }
    }
}

#[derive(Clone, Debug)]
pub struct CostInput {
    pub cost_id: String,
    pub generation_id: Option<String>,
    pub serving_endpoint: Option<String>,
    pub model: String,
    pub provider: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_input_tokens: u64,
    pub cache_write_input_tokens: u64,
    pub cache_write_rate_per_token: Option<f64>,
    pub total_tokens: u64,
    pub unit_prices: Option<UnitPrices>,
    pub provider_cost_usd: Option<f64>,
    pub reconciliation: Reconciliation,
}

impl CostInput {
    pub fn record(&self) -> (Json, Total) {
        let prices = self.unit_prices.filter(|_| {
            self.cache_write_input_tokens == 0 || self.cache_write_rate_per_token.is_some()
        });
        let (priced_tokens, unpriced_tokens, pico, computed, reconciliation) = match prices {
            Some(prices) => {
                let pico = self.computed_pico(prices);
                (
                    self.total_tokens,
                    0,
                    pico,
                    Some(pico_to_usd(pico)),
                    self.reconciliation,
                )
            }
            None => (0, self.total_tokens, 0, None, Reconciliation::Unavailable),
        };
        let cost = Json::object(vec![
            ("cost_id", Json::string(&self.cost_id)),
            ("basis", Json::string("hutch_computed")),
            ("generation_id", Json::from(self.generation_id.clone())),
            (
                "serving_endpoint",
                Json::from(self.serving_endpoint.clone()),
            ),
            ("model", Json::string(&self.model)),
            ("provider", Json::string(&self.provider)),
            ("input_tokens", Json::from(self.input_tokens)),
            ("output_tokens", Json::from(self.output_tokens)),
            ("cached_input_tokens", Json::from(self.cached_input_tokens)),
            ("total_tokens", Json::from(self.total_tokens)),
            ("priced_tokens", Json::from(priced_tokens)),
            ("unpriced_tokens", Json::from(unpriced_tokens)),
            ("pricing_available", Json::from(prices.is_some())),
            ("unit_prices", unit_prices_json(prices)),
            ("computed_usd", Json::from(computed)),
            ("provider_cost_usd", Json::from(self.provider_cost_usd)),
            ("reconciliation", Json::string(reconciliation.as_str())),
        ]);
        let total = Total::new().added(pico, priced_tokens, unpriced_tokens, prices.is_some());
        (cost, total)
    }

    fn computed_pico(&self, prices: UnitPrices) -> i64 {
        let input = input_pico_with_cache_write(
            self.input_tokens,
            self.cached_input_tokens,
            self.cache_write_input_tokens,
            self.cache_write_rate_per_token,
            prices,
        );
        let completion = usd_to_pico(prices.completion).saturating_mul(self.output_tokens as i64);
        input.saturating_add(completion)
    }
}

#[derive(Clone, Debug)]
pub struct NonTokenCostInput<'a> {
    pub cost_id: &'a str,
    pub model: &'a str,
    pub provider: &'a str,
    pub serving_endpoint: Option<&'a str>,
    pub known_usd: Option<f64>,
    pub provider_cost_usd: Option<f64>,
}

impl NonTokenCostInput<'_> {
    pub fn record(&self) -> (Json, Total) {
        let known = self
            .known_usd
            .filter(|value| value.is_finite() && *value >= 0.0);
        let cost = Json::object(vec![
            ("cost_id", Json::string(self.cost_id)),
            ("basis", Json::string("hutch_computed")),
            ("generation_id", Json::Null),
            (
                "serving_endpoint",
                Json::from(self.serving_endpoint.map(str::to_string)),
            ),
            ("model", Json::string(self.model)),
            ("provider", Json::string(self.provider)),
            ("input_tokens", Json::from(0u64)),
            ("output_tokens", Json::from(0u64)),
            ("cached_input_tokens", Json::from(0u64)),
            ("total_tokens", Json::from(0u64)),
            ("priced_tokens", Json::from(0u64)),
            ("unpriced_tokens", Json::from(0u64)),
            ("pricing_available", Json::from(known.is_some())),
            ("unit_prices", Json::Null),
            ("computed_usd", Json::from(known)),
            ("provider_cost_usd", Json::from(self.provider_cost_usd)),
            ("reconciliation", Json::string("unavailable")),
        ]);
        let total = Total::new().added(known.map(usd_to_pico).unwrap_or(0), 0, 0, known.is_some());
        (cost, total)
    }
}

pub fn input_pico(input_tokens: u64, cached_input_tokens: u64, prices: UnitPrices) -> i64 {
    let cached = cached_input_tokens.min(input_tokens);
    let uncached = input_tokens - cached;
    let prompt = usd_to_pico(prices.prompt).saturating_mul(uncached as i64);
    let cache = usd_to_pico(prices.cache_read).saturating_mul(cached as i64);
    prompt.saturating_add(cache)
}

/// Input cost split into uncached prompt tokens, cache-read tokens and
/// cache-write tokens. Write tokens are priced at the write rate when present.
pub fn input_pico_with_cache_write(
    input_tokens: u64,
    cached_input_tokens: u64,
    cache_write_tokens: u64,
    cache_write_rate: Option<f64>,
    prices: UnitPrices,
) -> i64 {
    let cached = cached_input_tokens.min(input_tokens);
    let remaining = input_tokens - cached;
    let writes = cache_write_tokens.min(remaining);
    let uncached = remaining - writes;
    let prompt = usd_to_pico(prices.prompt).saturating_mul(uncached as i64);
    let cache = usd_to_pico(prices.cache_read).saturating_mul(cached as i64);
    let write = cache_write_rate
        .map(|rate| usd_to_pico(rate).saturating_mul(writes as i64))
        .unwrap_or(0);
    prompt.saturating_add(cache).saturating_add(write)
}

pub fn stored_input_cost_usd(cost: &Json) -> Option<f64> {
    let prices = stored_unit_prices(cost)?;
    let input = cost.get("input_tokens").and_then(Json::as_u64)?;
    let cached = cost.get("cached_input_tokens").and_then(Json::as_u64)?;
    Some(pico_to_usd(input_pico(input, cached, prices)))
}

fn stored_unit_prices(cost: &Json) -> Option<UnitPrices> {
    let prices = cost.get("unit_prices")?;
    if matches!(prices, Json::Null) {
        return None;
    }
    Some(UnitPrices {
        prompt: prices.get("prompt")?.as_f64()?,
        completion: prices.get("completion")?.as_f64()?,
        cache_read: prices.get("cache_read")?.as_f64()?,
    })
}

fn unit_prices_json(prices: Option<UnitPrices>) -> Json {
    match prices {
        Some(prices) => Json::object(vec![
            ("prompt", Json::from(prices.prompt)),
            ("completion", Json::from(prices.completion)),
            ("cache_read", Json::from(prices.cache_read)),
        ]),
        None => Json::Null,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Total {
    pub pico_usd: i64,
    pub priced_tokens: u64,
    pub unpriced_tokens: u64,
    pub ticks: u64,
    pub unpriced_records: u64,
    all_priced: bool,
}

impl Total {
    pub fn new() -> Self {
        Self {
            pico_usd: 0,
            priced_tokens: 0,
            unpriced_tokens: 0,
            ticks: 0,
            unpriced_records: 0,
            all_priced: true,
        }
    }

    pub fn added(
        mut self,
        pico_usd: i64,
        priced_tokens: u64,
        unpriced_tokens: u64,
        available: bool,
    ) -> Self {
        self.pico_usd = self.pico_usd.saturating_add(pico_usd);
        self.priced_tokens = self.priced_tokens.saturating_add(priced_tokens);
        self.unpriced_tokens = self.unpriced_tokens.saturating_add(unpriced_tokens);
        self.ticks += 1;
        let unpriced = !available || unpriced_tokens > 0;
        if unpriced {
            self.unpriced_records += 1;
        }
        self.all_priced &= !unpriced;
        self
    }

    pub fn pricing_available(&self) -> bool {
        self.ticks > 0 && self.all_priced
    }

    pub fn merged(mut self, other: Total) -> Self {
        self.pico_usd = self.pico_usd.saturating_add(other.pico_usd);
        self.priced_tokens = self.priced_tokens.saturating_add(other.priced_tokens);
        self.unpriced_tokens = self.unpriced_tokens.saturating_add(other.unpriced_tokens);
        self.ticks = self.ticks.saturating_add(other.ticks);
        self.unpriced_records = self.unpriced_records.saturating_add(other.unpriced_records);
        self.all_priced &= other.all_priced;
        self
    }

    pub fn spent_usd(&self) -> Option<f64> {
        if self.pricing_available() {
            Some(pico_to_usd(self.pico_usd))
        } else {
            None
        }
    }

    /// Known priced subtotal in USD; `None` when no ticks exist. When any tick
    /// is unpriced, callers keep `spent_usd()` null and report this subtotal
    /// beside the unknown markers, never as the bucket total.
    pub fn known_subtotal_usd(&self) -> Option<f64> {
        (self.ticks > 0).then(|| pico_to_usd(self.pico_usd))
    }
}

impl Default for Total {
    fn default() -> Self {
        Self::new()
    }
}

pub fn money_json(total: &Total) -> Json {
    Json::object(vec![
        ("known", Json::from(total.pricing_available())),
        (
            "amount_usd",
            match total.spent_usd() {
                Some(value) => Json::from(value),
                None => Json::Null,
            },
        ),
        (
            "basis",
            Json::string(if total.pricing_available() {
                "hutch_computed"
            } else {
                "unknown"
            }),
        ),
    ])
}
#[cfg(test)]
mod tests {
    use super::*;

    fn prices() -> UnitPrices {
        UnitPrices {
            prompt: 0.000000026,
            completion: 0.00000026,
            cache_read: 0.0000000013,
        }
    }

    fn input() -> CostInput {
        CostInput {
            cost_id: "cost-1".to_string(),
            generation_id: None,
            serving_endpoint: Some("Sail Research".to_string()),
            model: "model".to_string(),
            provider: "provider".to_string(),
            input_tokens: 4_412,
            output_tokens: 137,
            cached_input_tokens: 1_792,
            cache_write_input_tokens: 0,
            cache_write_rate_per_token: None,
            total_tokens: 4_549,
            unit_prices: Some(prices()),
            provider_cost_usd: None,
            reconciliation: Reconciliation::Unavailable,
        }
    }

    #[test]
    fn prices_the_sail_research_endpoint_exactly() {
        let (_, total) = input().record();
        assert_eq!(total.pico_usd, 106_069_600);
        assert_eq!(total.priced_tokens, 4_549);
        assert_eq!(total.unpriced_tokens, 0);
        assert!(total.pricing_available());
    }

    #[test]
    fn unknown_price_is_never_zero_cost() {
        let mut cost = input();
        cost.unit_prices = None;
        let (json, total) = cost.record();
        assert_eq!(json.get("computed_usd"), Some(&Json::Null));
        assert_eq!(
            json.get("pricing_available").and_then(Json::as_bool),
            Some(false)
        );
        assert_eq!(total.spent_usd(), None);
        assert_eq!(total.unpriced_tokens, 4_549);
    }
}
