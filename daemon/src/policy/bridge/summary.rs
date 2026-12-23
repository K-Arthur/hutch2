//! Parses ZeroClaw's human-readable permission summary into the small set of
//! known fields the bridge consumes. Unknown comma segments stay attached to
//! the previous value so shell commands with commas are not truncated.

const SUMMARY_FIELDS: &[&str] = &["method", "url", "path", "command", "to", "recipient"];

pub(super) struct SummaryFields {
    fields: Vec<(&'static str, String)>,
    pub(super) raw: String,
}

impl SummaryFields {
    pub(super) fn parse(summary: &str) -> Self {
        let mut fields: Vec<(&'static str, String)> = Vec::new();
        for segment in summary.split(", ") {
            if let Some((key, value)) = known_segment(segment) {
                fields.push((key, value.trim().to_string()));
            } else if let Some((_, value)) = fields.last_mut() {
                value.push_str(", ");
                value.push_str(segment);
            }
        }
        Self {
            fields,
            raw: summary.to_string(),
        }
    }

    pub(super) fn get(&self, key: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.trim_end_matches([',', ';']).trim())
            .filter(|value| !value.is_empty())
    }
}

fn known_segment(segment: &str) -> Option<(&'static str, String)> {
    let (name, value) = segment.split_once(':')?;
    let name = name.trim().to_ascii_lowercase();
    let key = SUMMARY_FIELDS.iter().find(|field| **field == name)?;
    Some((*key, value.to_string()))
}
