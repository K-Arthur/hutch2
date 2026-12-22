use std::collections::HashSet;

use crate::transcript::{CostSummary, Item, ItemKind, TimelineBuilder};
use crate::work::question::QuestionCard;

pub(super) const EMPTY_ITEMS: &[Item] = &[];

pub(crate) struct TimelineCache<K> {
    pub(super) key: Option<K>,
    pub(super) builder: Option<TimelineBuilder>,
    pub(super) base_len: usize,
    pub(super) separate: Option<Vec<Item>>,
    pub(super) incremental: bool,
    pub(super) last_tool: Option<usize>,
    pub(super) cost: CostSummary,
    pub(super) pending_questions: Vec<QuestionCard>,
}

impl<K> Default for TimelineCache<K> {
    fn default() -> Self {
        Self {
            key: None,
            builder: None,
            base_len: 0,
            separate: None,
            incremental: false,
            last_tool: None,
            cost: CostSummary::default(),
            pending_questions: Vec::new(),
        }
    }
}

impl<K> TimelineCache<K> {
    pub(super) fn items(&self) -> &[Item] {
        if let Some(items) = &self.separate {
            items.as_slice()
        } else if let Some(builder) = &self.builder {
            builder.items()
        } else {
            EMPTY_ITEMS
        }
    }

    pub(super) fn clear_state(&mut self) {
        self.key = None;
        self.builder = None;
        self.base_len = 0;
        self.separate = None;
        self.incremental = false;
        self.last_tool = None;
        self.cost = CostSummary::default();
        self.pending_questions.clear();
    }

    pub(super) fn finish_with_overlay(&mut self) {
        let Some(builder) = self.builder.as_mut() else {
            return;
        };
        self.base_len = builder.items.len();
        let overlay = builder.finish_overlay();
        builder.items.extend(overlay);
        self.last_tool = builder.last_tool();
        self.cost = builder.cost();
        self.pending_questions = builder.pending_questions().to_vec();
    }
}

pub(super) fn approval_ids_in(items: &[Item]) -> HashSet<&str> {
    items
        .iter()
        .filter_map(|item| match &item.kind {
            ItemKind::Approval(id) => Some(id.as_str()),
            _ => None,
        })
        .collect()
}

pub(super) fn last_tool_index(items: &[Item]) -> Option<usize> {
    items
        .iter()
        .rposition(|item| matches!(item.kind, ItemKind::Tool(_)))
}
