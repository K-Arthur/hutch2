use crate::json::Json;
use crate::supervisor::coding::CodingError;

const CONTEXT: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HunkLine {
    pub op: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: u32,
    pub old_len: u32,
    pub new_start: u32,
    pub new_len: u32,
    pub lines: Vec<HunkLine>,
}

impl Hunk {
    pub fn to_json(&self) -> Json {
        Json::object(vec![
            ("old_start", Json::from(self.old_start)),
            ("old_len", Json::from(self.old_len)),
            ("new_start", Json::from(self.new_start)),
            ("new_len", Json::from(self.new_len)),
            (
                "lines",
                Json::Array(
                    self.lines
                        .iter()
                        .map(|line| {
                            Json::object(vec![
                                ("op", Json::string(&line.op)),
                                ("text", Json::string(&line.text)),
                            ])
                        })
                        .collect(),
                ),
            ),
        ])
    }

    pub fn from_json(value: &Json) -> Result<Self, String> {
        let lines = value
            .get("lines")
            .and_then(Json::as_array)
            .ok_or_else(|| "hunk has no lines".to_string())?
            .iter()
            .map(|line| {
                Ok(HunkLine {
                    op: line
                        .get("op")
                        .and_then(Json::as_str)
                        .ok_or_else(|| "hunk line has no op".to_string())?
                        .to_string(),
                    text: line
                        .get("text")
                        .and_then(Json::as_str)
                        .ok_or_else(|| "hunk line has no text".to_string())?
                        .to_string(),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Self {
            old_start: value.get("old_start").and_then(Json::as_u32).unwrap_or(0),
            old_len: value.get("old_len").and_then(Json::as_u32).unwrap_or(0),
            new_start: value.get("new_start").and_then(Json::as_u32).unwrap_or(0),
            new_len: value.get("new_len").and_then(Json::as_u32).unwrap_or(0),
            lines,
        })
    }
}

#[derive(Clone, Debug)]
enum Op {
    Equal(String),
    Remove(String),
    Add(String),
}

pub fn make_hunks(old: &str, new: &str) -> Vec<Hunk> {
    if old == new {
        return Vec::new();
    }
    let old_lines = split_lines(old);
    let new_lines = split_lines(new);
    let ops = diff_ops(&old_lines, &new_lines);
    build_hunks(&ops)
}

pub fn apply_hunks(old: &str, hunks: &[Hunk]) -> Result<String, CodingError> {
    let old_lines = split_lines(old);
    let mut cursor = 0usize;
    let mut out = String::new();
    for hunk in hunks {
        let start = hunk.old_start.saturating_sub(1) as usize;
        if start < cursor || start > old_lines.len() {
            return Err(CodingError::new(
                "apply_failed",
                format!("hunk starts at {} outside baseline", hunk.old_start),
            ));
        }
        while cursor < start {
            out.push_str(&old_lines[cursor]);
            cursor += 1;
        }
        let (next_cursor, old_seen, new_seen) = apply_one(&old_lines, cursor, hunk, &mut out)?;
        if old_seen != hunk.old_len || new_seen != hunk.new_len {
            return Err(CodingError::new(
                "apply_failed",
                "hunk line counts do not match the stored hunk",
            ));
        }
        cursor = next_cursor;
    }
    while cursor < old_lines.len() {
        out.push_str(&old_lines[cursor]);
        cursor += 1;
    }
    Ok(out)
}

fn apply_one(
    old_lines: &[String],
    mut cursor: usize,
    hunk: &Hunk,
    out: &mut String,
) -> Result<(usize, u32, u32), CodingError> {
    let mut old_seen = 0u32;
    let mut new_seen = 0u32;
    for line in &hunk.lines {
        match line.op.as_str() {
            "context" => {
                expect_line(old_lines, cursor, &line.text)?;
                out.push_str(&line.text);
                cursor += 1;
                old_seen += 1;
                new_seen += 1;
            }
            "remove" => {
                expect_line(old_lines, cursor, &line.text)?;
                cursor += 1;
                old_seen += 1;
            }
            "add" => {
                out.push_str(&line.text);
                new_seen += 1;
            }
            other => {
                return Err(CodingError::new(
                    "apply_failed",
                    format!("unknown hunk op {other}"),
                ));
            }
        }
    }
    Ok((cursor, old_seen, new_seen))
}

fn expect_line(lines: &[String], cursor: usize, expected: &str) -> Result<(), CodingError> {
    match lines.get(cursor) {
        Some(actual) if actual == expected => Ok(()),
        _ => Err(CodingError::new(
            "apply_failed",
            format!("baseline mismatch at line {}", cursor + 1),
        )),
    }
}

pub fn render_patch(path: &str, hunks: &[Hunk]) -> String {
    let mut text = format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n");
    for hunk in hunks {
        text.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            hunk.old_start, hunk.old_len, hunk.new_start, hunk.new_len
        ));
        for line in &hunk.lines {
            let prefix = match line.op.as_str() {
                "add" => '+',
                "remove" => '-',
                _ => ' ',
            };
            text.push(prefix);
            text.push_str(&line.text);
            if !line.text.ends_with('\n') {
                text.push('\n');
            }
        }
    }
    text
}

pub fn added_removed(hunks: &[Hunk]) -> (u32, u32) {
    let mut added = 0;
    let mut removed = 0;
    for hunk in hunks {
        for line in &hunk.lines {
            match line.op.as_str() {
                "add" => added += 1,
                "remove" => removed += 1,
                _ => {}
            }
        }
    }
    (added, removed)
}

fn split_lines(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    text.split_inclusive('\n').map(str::to_string).collect()
}

fn diff_ops(old: &[String], new: &[String]) -> Vec<Op> {
    let (prefix, old_mid, new_mid) = trim_prefix(old, new);
    let suffix = common_suffix(old_mid, new_mid);
    let old_core = &old_mid[..old_mid.len() - suffix];
    let new_core = &new_mid[..new_mid.len() - suffix];
    let mut ops: Vec<Op> = prefix.iter().map(|line| Op::Equal(line.clone())).collect();
    ops.extend(lcs_ops(old_core, new_core));
    for line in &old_mid[old_mid.len() - suffix..] {
        ops.push(Op::Equal(line.clone()));
    }
    ops
}

fn trim_prefix<'a>(
    old: &'a [String],
    new: &'a [String],
) -> (&'a [String], &'a [String], &'a [String]) {
    let mut common = 0;
    while common < old.len() && common < new.len() && old[common] == new[common] {
        common += 1;
    }
    (&old[..common], &old[common..], &new[common..])
}

fn common_suffix(old: &[String], new: &[String]) -> usize {
    let mut count = 0;
    while count < old.len()
        && count < new.len()
        && old[old.len() - 1 - count] == new[new.len() - 1 - count]
    {
        count += 1;
    }
    count
}

fn lcs_ops(old: &[String], new: &[String]) -> Vec<Op> {
    let rows = old.len() + 1;
    let cols = new.len() + 1;
    let mut table = vec![0u32; rows * cols];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            table[i * cols + j] = if old[i] == new[j] {
                table[(i + 1) * cols + j + 1] + 1
            } else {
                table[(i + 1) * cols + j].max(table[i * cols + j + 1])
            };
        }
    }
    let mut ops = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < old.len() && j < new.len() {
        if old[i] == new[j] {
            ops.push(Op::Equal(old[i].clone()));
            i += 1;
            j += 1;
        } else if table[(i + 1) * cols + j] >= table[i * cols + j + 1] {
            ops.push(Op::Remove(old[i].clone()));
            i += 1;
        } else {
            ops.push(Op::Add(new[j].clone()));
            j += 1;
        }
    }
    while i < old.len() {
        ops.push(Op::Remove(old[i].clone()));
        i += 1;
    }
    while j < new.len() {
        ops.push(Op::Add(new[j].clone()));
        j += 1;
    }
    ops
}

fn build_hunks(ops: &[Op]) -> Vec<Hunk> {
    let changed: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter(|(_, op)| !matches!(op, Op::Equal(_)))
        .map(|(index, _)| index)
        .collect();
    let mut hunks = Vec::new();
    let mut index = 0;
    while index < changed.len() {
        let first = changed[index];
        let mut last = first;
        while index + 1 < changed.len() && changed[index + 1] - last <= CONTEXT * 2 {
            index += 1;
            last = changed[index];
        }
        let start = first.saturating_sub(CONTEXT);
        let end = (last + CONTEXT + 1).min(ops.len());
        hunks.push(make_hunk(ops, start, end));
        index += 1;
    }
    hunks
}

fn make_hunk(ops: &[Op], start: usize, end: usize) -> Hunk {
    let mut old_before = 0u32;
    let mut new_before = 0u32;
    for op in &ops[..start] {
        match op {
            Op::Equal(_) => {
                old_before += 1;
                new_before += 1;
            }
            Op::Remove(_) => old_before += 1,
            Op::Add(_) => new_before += 1,
        }
    }
    let mut old_len = 0u32;
    let mut new_len = 0u32;
    let mut lines = Vec::new();
    for op in &ops[start..end] {
        match op {
            Op::Equal(text) => {
                old_len += 1;
                new_len += 1;
                lines.push(HunkLine {
                    op: "context".to_string(),
                    text: text.clone(),
                });
            }
            Op::Remove(text) => {
                old_len += 1;
                lines.push(HunkLine {
                    op: "remove".to_string(),
                    text: text.clone(),
                });
            }
            Op::Add(text) => {
                new_len += 1;
                lines.push(HunkLine {
                    op: "add".to_string(),
                    text: text.clone(),
                });
            }
        }
    }
    Hunk {
        old_start: old_before + 1,
        old_len,
        new_start: new_before + 1,
        new_len,
        lines,
    }
}
