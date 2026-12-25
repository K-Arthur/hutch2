//! The delivery check, read for the TUI. Numbers and verdicts come from the
//! daemon's report; a measurement that was not taken says so instead of passing.

use serde_json::Value;

use super::creator_plan::clock;
use super::creator_text::{str_at, str_field};

const LUFS_TARGET: f64 = -14.0;
const LUFS_TOLERANCE: f64 = 1.5;
const PEAK_LIMIT_DBTP: f64 = -1.0;
const SYNC_LIMIT_MS: f64 = 40.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckState {
    Pass,
    Fail,
    Unchecked,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub id: &'static str,
    pub label: &'static str,
    pub value: String,
    pub state: CheckState,
    pub limit: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub id: String,
    pub label: String,
    pub at: String,
    pub severity: String,
    pub resolution: String,
    pub detail: String,
    pub frames: usize,
    pub sheet: String,
}

impl Finding {
    pub fn dismissed(&self) -> bool {
        self.resolution == "dismissed_intentional"
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct QcCard {
    pub qc_id: String,
    pub path: String,
    pub ready: bool,
    pub checks: Vec<Check>,
    pub findings: Vec<Finding>,
    /// Whether the render contains generated media. `None` means the render
    /// job did not say, which is shown as unknown, never as "no".
    pub synthetic: Option<bool>,
}

pub fn kind_label(kind: &str) -> String {
    let known = match kind {
        "black_frame" => "Black frame",
        "frozen_frame" => "Frozen frame",
        "sync_drift" => "Audio out of sync",
        "loudness_violation" => "Loudness off target",
        "true_peak_violation" => "True peak too high",
        "silent_tail" => "Silent ending",
        "clipped_tail" => "Clipped ending",
        "clipped_audio" => "Clipped audio",
        "safe_zone_overlap" => "Caption outside safe zone",
        other => return other.replace('_', " "),
    };
    known.to_string()
}

fn minus(text: String) -> String {
    text.replace('-', "−")
}

fn check(id: &'static str, label: &'static str, limit: &'static str) -> Check {
    Check {
        id,
        label,
        value: "Not measured".into(),
        state: CheckState::Unchecked,
        limit,
    }
}

fn judged(mut base: Check, value: String, pass: bool) -> Check {
    base.value = value;
    base.state = if pass {
        CheckState::Pass
    } else {
        CheckState::Fail
    };
    base
}

fn sync_check(report: &Value) -> Check {
    let base = check("sync", "Sync", "within 40 ms");
    match report.get("sync_offset_ms").and_then(Value::as_f64) {
        Some(ms) => judged(
            base,
            format!("{} ms", ms.abs().round()),
            ms.abs() <= SYNC_LIMIT_MS,
        ),
        None => base,
    }
}

fn loudness_checks(report: &Value) -> [Check; 2] {
    let loudness = report.get("loudness");
    let measured = |key: &str| loudness.and_then(|l| l.get(key)).and_then(Value::as_f64);
    let loud = check("loudness", "Loudness", "−14 LUFS ± 1.5");
    let peak = check("peak", "True peak", "below −1 dBTP");
    [
        match measured("integrated_lufs") {
            Some(v) => judged(
                loud,
                minus(format!("{v:.1} LUFS")),
                (v - LUFS_TARGET).abs() <= LUFS_TOLERANCE,
            ),
            None => loud,
        },
        match measured("true_peak_dbtp") {
            Some(v) => judged(peak, minus(format!("{v:.1} dBTP")), v <= PEAK_LIMIT_DBTP),
            None => peak,
        },
    ]
}

fn safe_zone_check(report: &Value, findings: &[Finding]) -> Check {
    let base = check("safe_zone", "Safe zone", "captions inside the margins");
    let ran = report
        .get("checks_run")
        .and_then(Value::as_array)
        .is_some_and(|run| run.iter().any(|c| c.as_str() == Some("safe_zone_overlap")));
    if !ran {
        return Check {
            value: "Not checked".into(),
            ..base
        };
    }
    let hit = report
        .get("findings")
        .and_then(Value::as_array)
        .is_some_and(|all| {
            all.iter()
                .zip(findings)
                .any(|(raw, f)| str_at(raw, "kind") == "safe_zone_overlap" && !f.dismissed())
        });
    judged(
        base,
        if hit { "Caption overlaps" } else { "Clear" }.into(),
        !hit,
    )
}

fn finding(raw: &Value) -> Finding {
    let evidence = raw.get("evidence");
    Finding {
        id: str_field(raw, "finding_id"),
        label: kind_label(str_at(raw, "kind")),
        at: clock(raw.get("at_us").and_then(Value::as_u64).unwrap_or(0)),
        severity: str_field(raw, "severity"),
        resolution: match str_at(raw, "resolution") {
            "" => "pending".to_string(),
            other => other.to_string(),
        },
        detail: str_field(raw, "detail"),
        frames: evidence
            .and_then(|e| e.get("frame_timestamps_us"))
            .and_then(Value::as_array)
            .map_or(0, Vec::len),
        sheet: evidence.map_or(String::new(), |e| str_field(e, "contact_sheet")),
    }
}

impl QcCard {
    pub fn from_report(report: &Value, synthetic: Option<bool>) -> Self {
        let findings: Vec<Finding> = report
            .get("findings")
            .and_then(Value::as_array)
            .map_or_else(Vec::new, |all| all.iter().map(finding).collect());
        let [loud, peak] = loudness_checks(report);
        let checks = vec![
            sync_check(report),
            loud,
            peak,
            safe_zone_check(report, &findings),
        ];
        Self {
            qc_id: str_field(report, "qc_id"),
            path: str_field(report, "path"),
            ready: report.get("ready_for_delivery").and_then(Value::as_bool) == Some(true),
            checks,
            findings,
            synthetic,
        }
    }

    pub fn blocking(&self) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity == "block" && !f.dismissed())
            .count()
    }

    pub fn warnings(&self) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity != "block" && !f.dismissed())
            .count()
    }

    pub fn dismissed(&self) -> usize {
        self.findings.iter().filter(|f| f.dismissed()).count()
    }
}
