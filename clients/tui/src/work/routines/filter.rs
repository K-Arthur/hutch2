//! The Routines screen's filter: All, On, Failing, Needs you or Paused.
//! Counts and filtering read the full list `/v1/routines` returned, not the
//! filtered rows.

use super::view::RoutineView;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RoutineFilter {
    #[default]
    All,
    On,
    Failing,
    NeedsYou,
    Paused,
}

impl RoutineFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "ALL",
            Self::On => "ON",
            Self::Failing => "FAILING",
            Self::NeedsYou => "NEEDS YOU",
            Self::Paused => "PAUSED",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::All => Self::On,
            Self::On => Self::Failing,
            Self::Failing => Self::NeedsYou,
            Self::NeedsYou => Self::Paused,
            Self::Paused => Self::All,
        }
    }

    pub fn matches(self, row: &RoutineView) -> bool {
        match self {
            Self::All => true,
            Self::On => !row.paused,
            Self::Failing => row
                .outcome
                .as_ref()
                .is_some_and(|outcome| outcome.status == "failed"),
            Self::NeedsYou => row.waiting_for_you,
            Self::Paused => row.paused,
        }
    }
}

/// The rows matching `filter`, in their original order.
pub fn filter_rows(all: &[RoutineView], filter: RoutineFilter) -> Vec<RoutineView> {
    all.iter()
        .filter(|row| filter.matches(row))
        .cloned()
        .collect()
}
