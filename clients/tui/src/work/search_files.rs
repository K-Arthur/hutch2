//! File/deliverable hits for the shared Search screen.

use crate::work::files::Deliverable;

use super::search::{SearchHit, SearchKind, SearchTarget};

pub fn file_hits(needle: &str, files: &[Deliverable]) -> Vec<SearchHit> {
    files
        .iter()
        .enumerate()
        .filter_map(|(index, file)| {
            let haystack = format!(
                "{} {} {} {} {} {} {}",
                file.name,
                file.kind,
                file.status,
                file.author(),
                file.summary,
                file.prompt,
                file.content
            )
            .to_lowercase();
            if !haystack.contains(needle) {
                return None;
            }
            let subtitle = match (file.kind.trim(), file.summary.trim()) {
                ("", "") => file.state_word(),
                ("", summary) => summary.to_string(),
                (kind, "") => format!("{kind} · {}", file.state_word()),
                (kind, summary) => format!("{kind} · {summary}"),
            };
            Some(SearchHit {
                kind: SearchKind::File,
                id: file.id.clone(),
                title: if file.name.trim().is_empty() {
                    file.id.clone()
                } else {
                    file.name.clone()
                },
                subtitle,
                target: SearchTarget::File(index),
            })
        })
        .collect()
}
