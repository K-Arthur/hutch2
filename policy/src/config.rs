use std::collections::{BTreeMap, BTreeSet};

use crate::model::ActionClass;

#[derive(Clone, Debug, PartialEq)]
pub struct AllowEntry {
    pub id: String,
    pub value: String,
    pub classes: Vec<ActionClass>,
    pub auto_allow: bool,
}

impl AllowEntry {
    pub fn covers(&self, class: ActionClass) -> bool {
        self.classes.is_empty() || self.classes.contains(&class)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DomainEntry {
    pub id: String,
    pub value: String,
    pub classes: Vec<ActionClass>,
    pub auto_allow: bool,
    pub private: bool,
    pub include_subdomains: bool,
}

impl DomainEntry {
    pub fn covers(&self, class: ActionClass) -> bool {
        self.classes.is_empty() || self.classes.contains(&class)
    }
}

/// One site in an assistant's capability grant. When supplied to `check`, a
/// browser action may only reach a host that matches both a grant here and a
/// domain entry in the global policy config; the grant narrows the policy
/// and can never widen it. An empty slice refuses every site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DomainGrant {
    pub value: String,
    pub include_subdomains: bool,
}

impl DomainGrant {
    pub fn covers(&self, host: &str) -> bool {
        let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
        let value = self.value.to_ascii_lowercase();
        if self.include_subdomains {
            host == value || host.ends_with(&format!(".{value}"))
        } else {
            host == value
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Allowlists {
    pub apps: Vec<AllowEntry>,
    pub paths: Vec<AllowEntry>,
    pub domains: Vec<DomainEntry>,
    pub commands: Vec<AllowEntry>,
}

impl Allowlists {
    pub fn empty() -> Self {
        Self {
            apps: Vec::new(),
            paths: Vec::new(),
            domains: Vec::new(),
            commands: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Caps {
    pub per_run_usd: Option<f64>,
    pub per_day_usd: Option<f64>,
    pub per_action_class_usd: BTreeMap<ActionClass, f64>,
}

impl Caps {
    pub fn none() -> Self {
        Self {
            per_run_usd: None,
            per_day_usd: None,
            per_action_class_usd: BTreeMap::new(),
        }
    }

    pub fn for_class(&self, class: ActionClass) -> Option<f64> {
        self.per_action_class_usd.get(&class).copied()
    }

    pub fn any_for(&self, class: ActionClass) -> bool {
        self.per_run_usd.is_some() || self.per_day_usd.is_some() || self.for_class(class).is_some()
    }

    pub fn validate(&self) -> Result<(), String> {
        for (name, value) in [
            ("caps.per_run_usd", self.per_run_usd),
            ("caps.per_day_usd", self.per_day_usd),
        ] {
            if let Some(value) = value
                && (!value.is_finite() || value < 0.0)
            {
                return Err(format!("{name} must be a non-negative number"));
            }
        }
        for (class, value) in &self.per_action_class_usd {
            if !value.is_finite() || *value < 0.0 {
                return Err(format!("caps.per_action_class_usd.{class} is invalid"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PolicyConfig {
    pub available: bool,
    pub unavailable_reason: Option<String>,
    pub version: String,
    pub park_ttl_seconds: u32,
    pub allowlists: Allowlists,
    pub caps: Caps,
    pub barred_classes: BTreeSet<ActionClass>,
}

impl PolicyConfig {
    pub fn fail_closed(reason: impl Into<String>) -> Self {
        Self {
            available: false,
            unavailable_reason: Some(reason.into()),
            version: crate::POLICY_CONFIG_LEGACY_VERSION.to_string(),
            park_ttl_seconds: 300,
            allowlists: Allowlists::empty(),
            caps: Caps::none(),
            barred_classes: BTreeSet::from([ActionClass::Sign]),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.version.is_empty() {
            return Err("policy_version must not be empty".to_string());
        }
        if !(30..=3600).contains(&self.park_ttl_seconds) {
            return Err("park_ttl_seconds must be between 30 and 3600".to_string());
        }
        self.caps.validate()?;
        let mut ids = BTreeSet::new();
        for entry in self
            .allowlists
            .apps
            .iter()
            .chain(self.allowlists.paths.iter())
            .chain(self.allowlists.commands.iter())
        {
            if entry.id.is_empty() || entry.value.is_empty() {
                return Err("allowlist entries need an id and a value".to_string());
            }
            if !ids.insert(entry.id.clone()) {
                return Err(format!("duplicate allowlist id {}", entry.id));
            }
        }
        for entry in &self.allowlists.domains {
            if entry.id.is_empty() || entry.value.is_empty() {
                return Err("domain entries need an id and a value".to_string());
            }
            if !ids.insert(entry.id.clone()) {
                return Err(format!("duplicate allowlist id {}", entry.id));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fail_closed_is_unavailable() {
        let config = PolicyConfig::fail_closed("missing");
        assert!(!config.available);
        assert_eq!(config.unavailable_reason.as_deref(), Some("missing"));
    }

    #[test]
    fn caps_reject_negative_values() {
        let mut caps = Caps::none();
        caps.per_run_usd = Some(-1.0);
        assert!(caps.validate().is_err());
    }

    #[test]
    fn an_entry_with_no_classes_covers_every_class() {
        let entry = AllowEntry {
            id: "a".to_string(),
            value: "/workspace".to_string(),
            classes: Vec::new(),
            auto_allow: false,
        };
        assert!(entry.covers(ActionClass::Delete));
    }
}
