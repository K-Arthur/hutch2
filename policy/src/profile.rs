use std::collections::BTreeMap;

use crate::model::{ActionClass, ProfileTier};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tiers {
    pub reads_freely: Vec<ActionClass>,
    pub writes_with_approval: Vec<ActionClass>,
    pub always_parked: Vec<ActionClass>,
    pub never_allowed: Vec<ActionClass>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProfileLookup {
    Absent,
    Present(PermissionProfile),
    Invalid(String),
}

impl ProfileLookup {
    pub fn invalid(reason: impl Into<String>) -> Self {
        Self::Invalid(reason.into())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionProfile {
    pub id: String,
    pub bot_id: String,
    pub tiers: Tiers,
    pub narrows_only: bool,
    pub source: String,
    pub approved_at: String,
}

impl PermissionProfile {
    pub fn validate(&self) -> Result<(), String> {
        if self.id.is_empty() || self.bot_id.is_empty() {
            return Err("profile id and bot_id are required".to_string());
        }
        if self.source.is_empty() || self.approved_at.is_empty() {
            return Err("profile source and approved_at are required".to_string());
        }
        if !self.narrows_only {
            return Err("narrows_only must be true; a profile may only narrow policy".to_string());
        }
        self.classification()?;
        Ok(())
    }

    pub fn tier_for(&self, class: ActionClass) -> Result<ProfileTier, String> {
        self.classification()?
            .get(&class)
            .copied()
            .ok_or_else(|| format!("profile {} does not classify {class}", self.id))
    }

    fn classification(&self) -> Result<BTreeMap<ActionClass, ProfileTier>, String> {
        let mut classes = BTreeMap::new();
        for (tier, values) in [
            (ProfileTier::ReadsFreely, &self.tiers.reads_freely),
            (
                ProfileTier::WritesWithApproval,
                &self.tiers.writes_with_approval,
            ),
            (ProfileTier::AlwaysParked, &self.tiers.always_parked),
            (ProfileTier::NeverAllowed, &self.tiers.never_allowed),
        ] {
            for class in values {
                if classes.insert(*class, tier).is_some() {
                    return Err(format!(
                        "profile {} places {} in more than one tier",
                        self.id, class
                    ));
                }
            }
        }
        for class in ActionClass::ALL {
            if !classes.contains_key(&class) {
                return Err(format!(
                    "profile {} does not classify {}; a malformed profile fails closed",
                    self.id, class
                ));
            }
        }
        Ok(classes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> PermissionProfile {
        PermissionProfile {
            id: "profile-1".to_string(),
            bot_id: "bot-1".to_string(),
            tiers: Tiers {
                reads_freely: vec![ActionClass::Read, ActionClass::Network],
                writes_with_approval: vec![ActionClass::Write, ActionClass::Other],
                always_parked: vec![ActionClass::Send, ActionClass::Execute],
                never_allowed: vec![
                    ActionClass::Pay,
                    ActionClass::Sign,
                    ActionClass::Delete,
                    ActionClass::Install,
                    ActionClass::Configure,
                ],
            },
            narrows_only: true,
            source: "user".to_string(),
            approved_at: "2026-12-12T00:00:00Z".to_string(),
        }
    }

    #[test]
    fn classifies_every_class_exactly_once() {
        let profile = profile();
        profile.validate().expect("valid");
        assert_eq!(
            profile.tier_for(ActionClass::Read),
            Ok(ProfileTier::ReadsFreely)
        );
        assert_eq!(
            profile.tier_for(ActionClass::Send),
            Ok(ProfileTier::AlwaysParked)
        );
    }

    #[test]
    fn a_duplicate_tier_is_malformed() {
        let mut profile = profile();
        profile.tiers.always_parked.push(ActionClass::Read);
        assert!(profile.validate().is_err());
    }

    #[test]
    fn an_incomplete_profile_is_malformed() {
        let mut profile = profile();
        profile
            .tiers
            .never_allowed
            .retain(|class| *class != ActionClass::Pay);
        assert!(profile.validate().is_err());
    }

    #[test]
    fn narrows_only_cannot_be_false() {
        let mut profile = profile();
        profile.narrows_only = false;
        assert!(profile.validate().is_err());
    }
}
