//! What an update changes: files added, removed and changed, and for text
//! files the lines removed and added, so the person can read the difference
//! before accepting it.

use std::collections::BTreeMap;

use crate::json::Json;

const MAX_LINES: usize = 2000;
const MAX_SHOWN: usize = 200;

/// Line edits from `old` to `new` as `("-"|"+", line)`, in order. Texts over
/// the line cap are reported as changed without line detail.
pub fn lines(old: &str, new: &str) -> Option<Vec<(char, String)>> {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    if a.len() > MAX_LINES || b.len() > MAX_LINES {
        return None;
    }
    let mut table = vec![vec![0u16; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            table[i][j] = if a[i] == b[j] {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }
    let (mut i, mut j, mut edits) = (0, 0, Vec::new());
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            i += 1;
            j += 1;
        } else if i < a.len() && (j == b.len() || table[i + 1][j] >= table[i][j + 1]) {
            edits.push(('-', a[i].to_string()));
            i += 1;
        } else {
            edits.push(('+', b[j].to_string()));
            j += 1;
        }
    }
    Some(edits)
}

/// Compare two file sets (`path -> (sha256, bytes)`).
pub fn files(
    old: &BTreeMap<String, (String, Vec<u8>)>,
    new: &BTreeMap<String, (String, Vec<u8>)>,
) -> Json {
    let mut out = Vec::new();
    for (path, (sha, bytes)) in new {
        match old.get(path) {
            None => out.push(row(path, "added", None)),
            Some((old_sha, _)) if old_sha == sha => {}
            Some((_, old_bytes)) => {
                let detail = match (std::str::from_utf8(old_bytes), std::str::from_utf8(bytes)) {
                    (Ok(a), Ok(b)) => lines(a, b),
                    _ => None,
                };
                out.push(row(path, "changed", detail));
            }
        }
    }
    for path in old.keys().filter(|path| !new.contains_key(*path)) {
        out.push(row(path, "removed", None));
    }
    Json::Array(out)
}

fn row(path: &str, change: &str, detail: Option<Vec<(char, String)>>) -> Json {
    let mut fields = vec![
        ("path", Json::string(path)),
        ("change", Json::string(change)),
    ];
    if let Some(edits) = detail {
        let shown: Vec<Json> = edits
            .iter()
            .take(MAX_SHOWN)
            .map(|(sign, line)| Json::string(format!("{sign}{line}")))
            .collect();
        fields.push(("lines", Json::Array(shown)));
        fields.push(("lines_cut", Json::from(edits.len() > MAX_SHOWN)));
    }
    Json::object(fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_edits_show_what_changed() {
        let edits = lines("a\nb\nc\n", "a\nc\nd\n").unwrap();
        assert_eq!(edits, vec![('-', "b".to_string()), ('+', "d".to_string())]);
    }

    #[test]
    fn file_sets_report_added_changed_and_removed() {
        let set = |items: &[(&str, &str)]| -> BTreeMap<String, (String, Vec<u8>)> {
            items
                .iter()
                .map(|(p, t)| {
                    (
                        p.to_string(),
                        (
                            crate::sha256::sha256_hex(t.as_bytes()),
                            t.as_bytes().to_vec(),
                        ),
                    )
                })
                .collect()
        };
        let old = set(&[("SKILL.md", "one\ntwo"), ("gone.md", "x")]);
        let new = set(&[("SKILL.md", "one\nthree"), ("new.md", "y")]);
        let text = files(&old, &new).to_string();
        assert!(
            text.contains(
                "\"path\":\"SKILL.md\",\"change\":\"changed\",\"lines\":[\"-two\",\"+three\"]"
            ),
            "{text}"
        );
        assert!(text.contains("\"path\":\"new.md\",\"change\":\"added\""));
        assert!(text.contains("\"path\":\"gone.md\",\"change\":\"removed\""));
    }
}
