//! Non-destructive script-to-take matching: aligns word-level transcripts to
//! script lines, detects retakes, false starts, fillers and mid-line pauses,
//! and ranks the cleanest takes without mutating source assets.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::captions::Word;
use crate::error::{EngineResult, invalid};

const FILLERS: &[&str] = &["um", "uh", "erm", "hmm", "ah", "like", "actually"];
const SEGMENT_GAP_US: u64 = 450_000;
const INTERNAL_PAUSE_US: u64 = 500_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptLineInput {
    pub line_id: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TakeInput {
    pub asset_id: String,
    #[serde(default)]
    pub path: Option<String>,
    pub words: Vec<Word>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptMatchRequest {
    #[serde(default)]
    pub script: Option<String>,
    #[serde(default)]
    pub script_lines: Option<Vec<ScriptLineInput>>,
    pub takes: Vec<TakeInput>,
    #[serde(default)]
    pub min_score: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectedTake {
    pub line_id: String,
    pub script_text: String,
    pub asset_id: String,
    pub path: Option<String>,
    pub in_us: u64,
    pub out_us: u64,
    pub transcript_text: String,
    pub score: f64,
    pub coverage: f64,
    pub precision: f64,
    pub filler_count: usize,
    pub max_internal_pause_us: u64,
    pub confidence: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RejectedTake {
    pub line_id: String,
    pub asset_id: String,
    pub in_us: u64,
    pub out_us: u64,
    pub transcript_text: String,
    pub score: f64,
    pub coverage: f64,
    pub filler_count: usize,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptMatchReport {
    pub selected_takes: Vec<SelectedTake>,
    pub rejected_takes: Vec<RejectedTake>,
    pub unmatched_lines: Vec<ScriptLineInput>,
    pub non_destructive: bool,
}

struct Candidate {
    asset_id: String,
    path: Option<String>,
    take_idx: usize,
    seg_idx: usize,
    in_us: u64,
    out_us: u64,
    words: Vec<Word>,
    tokens: Vec<String>,
    max_pause_us: u64,
}

pub fn match_script(request: &ScriptMatchRequest) -> EngineResult<ScriptMatchReport> {
    let lines = resolve_lines(request)?;
    if lines.is_empty() {
        return Err(invalid("invalid_script", "script has no speakable lines"));
    }
    if request.takes.is_empty() {
        return Err(invalid("invalid_takes", "at least one take is required"));
    }
    let min_score = request.min_score.unwrap_or(0.45).clamp(0.1, 0.99);
    let candidates = build_candidates(&request.takes);
    let mut selected_takes = Vec::new();
    let mut rejected_takes = Vec::new();
    let mut unmatched_lines = Vec::new();
    for line in &lines {
        match_line(
            line,
            &candidates,
            min_score,
            &mut selected_takes,
            &mut rejected_takes,
            &mut unmatched_lines,
        );
    }
    Ok(ScriptMatchReport {
        selected_takes,
        rejected_takes,
        unmatched_lines,
        non_destructive: true,
    })
}

fn match_line(
    line: &ScriptLineInput,
    candidates: &[Candidate],
    min_score: f64,
    selected: &mut Vec<SelectedTake>,
    rejected: &mut Vec<RejectedTake>,
    unmatched: &mut Vec<ScriptLineInput>,
) {
    let target_tokens = tokenize(&line.text);
    if target_tokens.is_empty() {
        return;
    }
    let mut scored: Vec<(usize, f64, f64, f64, usize, f64)> = Vec::new();
    for (idx, cand) in candidates.iter().enumerate() {
        let (cov, prec, fillers, score) = score_candidate(&target_tokens, cand);
        if cov >= 0.25 {
            let recency = (cand.take_idx as f64 * 0.005) + (cand.seg_idx as f64 * 0.001);
            scored.push((idx, cov, prec, score + recency, fillers, score));
        }
    }
    scored.sort_by(|a, b| b.3.total_cmp(&a.3));
    let Some(&(best_idx, best_cov, best_prec, _, best_fillers, raw_score)) = scored.first() else {
        unmatched.push(line.clone());
        return;
    };
    if raw_score < min_score {
        unmatched.push(line.clone());
        for (idx, cov, _, _, fillers, score) in scored {
            rejected.push(reject(
                line,
                &candidates[idx],
                cov,
                fillers,
                score,
                "lower_score",
            ));
        }
        return;
    }
    let best = &candidates[best_idx];
    selected.push(build_selected(
        line,
        best,
        best_cov,
        best_prec,
        best_fillers,
        raw_score,
    ));
    for &(idx, cov, _, _, fillers, score) in scored.iter().skip(1) {
        let cand = &candidates[idx];
        if !overlaps_selected(best, cand) {
            let reason = reject_reason(cov, fillers, cand.max_pause_us);
            rejected.push(reject(line, cand, cov, fillers, score, reason));
        }
    }
}

fn build_selected(
    line: &ScriptLineInput,
    best: &Candidate,
    cov: f64,
    prec: f64,
    fillers: usize,
    raw_score: f64,
) -> SelectedTake {
    SelectedTake {
        line_id: line.line_id.clone(),
        script_text: line.text.clone(),
        asset_id: best.asset_id.clone(),
        path: best.path.clone(),
        in_us: best.in_us,
        out_us: best.out_us,
        transcript_text: join_words(&best.words),
        score: raw_score,
        coverage: cov,
        precision: prec,
        filler_count: fillers,
        max_internal_pause_us: best.max_pause_us,
        confidence: (raw_score * 0.85 + cov * 0.15).clamp(0.0, 1.0),
    }
}

fn reject_reason(cov: f64, fillers: usize, max_pause_us: u64) -> &'static str {
    if cov < 0.78 {
        "partial_false_start"
    } else if fillers >= 2 {
        "filler_heavy"
    } else if max_pause_us > INTERNAL_PAUSE_US {
        "mid_line_pause"
    } else {
        "repeated_take"
    }
}

fn reject(
    line: &ScriptLineInput,
    cand: &Candidate,
    cov: f64,
    fillers: usize,
    score: f64,
    reason: &str,
) -> RejectedTake {
    RejectedTake {
        line_id: line.line_id.clone(),
        asset_id: cand.asset_id.clone(),
        in_us: cand.in_us,
        out_us: cand.out_us,
        transcript_text: join_words(&cand.words),
        score,
        coverage: cov,
        filler_count: fillers,
        reason: reason.to_string(),
    }
}

fn overlaps_selected(a: &Candidate, b: &Candidate) -> bool {
    a.asset_id == b.asset_id && a.in_us < b.out_us && b.in_us < a.out_us
}

fn resolve_lines(request: &ScriptMatchRequest) -> EngineResult<Vec<ScriptLineInput>> {
    if let Some(lines) = &request.script_lines {
        return Ok(lines
            .iter()
            .filter(|l| !l.text.trim().is_empty())
            .cloned()
            .collect());
    }
    let Some(script) = request.script.as_deref() else {
        return Err(invalid(
            "invalid_script",
            "script or script_lines is required",
        ));
    };
    let mut lines = Vec::new();
    for raw in script.lines() {
        let cleaned = strip_stage_notes(raw);
        if cleaned.is_empty() {
            continue;
        }
        lines.push(ScriptLineInput {
            line_id: format!("line_{:02}", lines.len() + 1),
            text: cleaned,
        });
    }
    Ok(lines)
}

fn strip_stage_notes(line: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for ch in line.chars() {
        match ch {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn build_candidates(takes: &[TakeInput]) -> Vec<Candidate> {
    let mut out = Vec::new();
    for (take_idx, take) in takes.iter().enumerate() {
        let mut current: Vec<Word> = Vec::new();
        let mut seg_idx = 0usize;
        for word in &take.words {
            if let Some(prev) = current.last()
                && word.start_us.saturating_sub(prev.end_us) > SEGMENT_GAP_US
            {
                out.push(make_candidate(take, take_idx, seg_idx, current));
                seg_idx += 1;
                current = Vec::new();
            }
            current.push(word.clone());
        }
        if !current.is_empty() {
            out.push(make_candidate(take, take_idx, seg_idx, current));
        }
    }
    out
}

fn make_candidate(
    take: &TakeInput,
    take_idx: usize,
    seg_idx: usize,
    words: Vec<Word>,
) -> Candidate {
    let in_us = words.first().map(|w| w.start_us).unwrap_or(0);
    let out_us = words.last().map(|w| w.end_us).unwrap_or(in_us);
    let max_pause_us = words
        .windows(2)
        .map(|w| w[1].start_us.saturating_sub(w[0].end_us))
        .max()
        .unwrap_or(0);
    let tokens = words
        .iter()
        .flat_map(|w| tokenize(&w.text))
        .collect::<Vec<_>>();
    Candidate {
        asset_id: take.asset_id.clone(),
        path: take.path.clone(),
        take_idx,
        seg_idx,
        in_us,
        out_us,
        words,
        tokens,
        max_pause_us,
    }
}

fn score_candidate(target: &[String], cand: &Candidate) -> (f64, f64, usize, f64) {
    let matched = lcs_len(target, &cand.tokens) as f64;
    let coverage = matched / target.len().max(1) as f64;
    let precision = matched / cand.tokens.len().max(1) as f64;
    let target_set: BTreeSet<&str> = target.iter().map(String::as_str).collect();
    let fillers = cand
        .tokens
        .iter()
        .filter(|t| FILLERS.contains(&t.as_str()) && !target_set.contains(t.as_str()))
        .count();
    let filler_pen = (fillers as f64 * 0.35).min(1.0);
    let pause_pen = if cand.max_pause_us > INTERNAL_PAUSE_US {
        ((cand.max_pause_us - INTERNAL_PAUSE_US) as f64 / 1_500_000.0).min(1.0)
    } else {
        0.0
    };
    let score =
        (0.60 * coverage + 0.20 * precision - 0.10 * filler_pen - 0.10 * pause_pen).clamp(0.0, 1.0);
    (coverage, precision, fillers, score)
}

fn lcs_len(a: &[String], b: &[String]) -> usize {
    let (m, n) = (a.len(), b.len());
    let mut prev = vec![0usize; n + 1];
    let mut curr = vec![0usize; n + 1];
    for i in 1..=m {
        for j in 1..=n {
            curr[j] = if a[i - 1] == b[j - 1] {
                prev[j - 1] + 1
            } else {
                prev[j].max(curr[j - 1])
            };
        }
        std::mem::swap(&mut prev, &mut curr);
        curr.fill(0);
    }
    prev[n]
}

fn tokenize(text: &str) -> Vec<String> {
    text.split(|ch: char| !ch.is_alphanumeric() && ch != '\'')
        .map(|tok| tok.trim_matches('\'').to_ascii_lowercase())
        .filter(|tok| !tok.is_empty())
        .collect()
}

fn join_words(words: &[Word]) -> String {
    words
        .iter()
        .map(|w| w.text.trim())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
