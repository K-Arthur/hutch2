use std::collections::BTreeMap;

use crate::config::{DomainGrant, PolicyConfig};
use crate::model::{ActionClass, Money, PolicyRequest};
use crate::profile::ProfileLookup;
use crate::standing::RuleLookup;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntentCheck {
    NotRun,
    Passed,
    Flagged,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpendSnapshot {
    pub run: Money,
    pub day: Money,
    pub by_class: BTreeMap<ActionClass, Money>,
}

impl SpendSnapshot {
    pub fn empty() -> Self {
        Self {
            run: Money::unknown(),
            day: Money::unknown(),
            by_class: BTreeMap::new(),
        }
    }

    pub fn class(&self, class: ActionClass) -> Option<Money> {
        self.by_class.get(&class).copied()
    }
}

impl Default for SpendSnapshot {
    fn default() -> Self {
        Self::empty()
    }
}

pub struct CheckInput<'a> {
    pub request: &'a PolicyRequest,
    pub config: &'a PolicyConfig,
    pub profile: ProfileLookup,
    pub standing_rule: RuleLookup,
    pub spend: &'a SpendSnapshot,
    pub now: &'a str,
    pub decision_id: &'a str,
    pub intent_check: IntentCheck,
    pub allowed_tools: Option<&'a [String]>,
    /// The assistant's own allowed sites, for browser actions. `None` means
    /// the action is not a browser action; `Some(&[])` refuses every site.
    pub allowed_domains: Option<&'a [DomainGrant]>,
}
