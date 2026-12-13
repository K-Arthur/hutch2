#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoneyBasis {
    HutchComputed,
    ProviderReported,
    Unknown,
}

impl MoneyBasis {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::HutchComputed => "hutch_computed",
            Self::ProviderReported => "provider_reported",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Money {
    pub known: bool,
    pub amount_usd: Option<f64>,
    pub basis: MoneyBasis,
}

impl Money {
    pub fn unknown() -> Self {
        Self {
            known: false,
            amount_usd: None,
            basis: MoneyBasis::Unknown,
        }
    }

    pub fn hutch(amount_usd: f64) -> Self {
        Self {
            known: true,
            amount_usd: Some(amount_usd),
            basis: MoneyBasis::HutchComputed,
        }
    }

    pub fn is_valid(&self) -> bool {
        match (self.known, self.amount_usd) {
            (true, Some(amount)) => amount.is_finite() && amount >= 0.0,
            (false, None) => self.basis == MoneyBasis::Unknown,
            _ => false,
        }
    }

    /// Only a Hutch-computed figure may authorise a spend decision. A
    /// provider-reported figure is evidence for reconciliation, never a basis
    /// for an allow.
    pub fn pico(&self) -> Option<i64> {
        if !self.known || self.basis != MoneyBasis::HutchComputed {
            return None;
        }
        self.amount_usd
            .filter(|amount| amount.is_finite() && *amount >= 0.0)
            .map(|amount| (amount * 1_000_000_000_000.0).round() as i64)
    }
}

pub fn pico_to_usd(value: i64) -> f64 {
    value as f64 / 1_000_000_000_000.0
}
