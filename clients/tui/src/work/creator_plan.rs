//! The edit plan the daemon holds, read for the TUI Creator screen. Every
//! count, runtime and cost is derived from the plan JSON each time; nothing is
//! cached beside it.

use serde_json::{Value, json};

use super::creator_text::{str_at, str_field, u64_field};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanPhase {
    NeedsYou,
    Approved,
    Rejected,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CutRow {
    pub segment_id: String,
    pub kept: bool,
    pub in_us: u64,
    pub out_us: u64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShortRow {
    pub short_id: String,
    pub hook: String,
    pub start_us: u64,
    pub end_us: u64,
    pub aspect: String,
    pub enabled: bool,
    pub platforms: Vec<String>,
}

/// Estimated cost of generated B-roll. A slot with no price makes the total
/// unavailable rather than a smaller number.
#[derive(Clone, Debug, PartialEq)]
pub enum Cost {
    None,
    Usd(f64),
    Unavailable,
}

/// A row the person can switch on or off when asking for changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanRow {
    Cut(usize),
    Short(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlanCard {
    pub plan_id: String,
    pub project_id: String,
    pub plan_hash: String,
    pub state: String,
    pub revision: u64,
    pub phase: PlanPhase,
    pub taken: Vec<bool>,
    pub cuts: Vec<CutRow>,
    pub shorts: Vec<ShortRow>,
    pub chapters: Vec<(u64, String)>,
    pub broll_slots: usize,
    pub cost: Cost,
    pub audit_blocked: bool,
    pub violations: Vec<String>,
}

fn is_dropped(item: &Value) -> bool {
    item.get("kept").and_then(Value::as_bool) == Some(false)
        || matches!(str_at(item, "action"), "drop" | "cut")
}

fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn phase(plan: &Value) -> PlanPhase {
    let approval = plan.get("approval").map_or("", |a| str_at(a, "state"));
    if approval == "approved" && str_at(plan, "state") == "approved" {
        PlanPhase::Approved
    } else if approval == "denied" {
        PlanPhase::Rejected
    } else {
        PlanPhase::NeedsYou
    }
}

fn cost_of(slots: &[Value]) -> Cost {
    let generated: Vec<&Value> = slots
        .iter()
        .filter(|slot| str_at(slot, "source") == "generated")
        .collect();
    if generated.is_empty() {
        return Cost::None;
    }
    let prices: Vec<f64> = generated
        .iter()
        .filter_map(|slot| slot.get("estimated_cost_usd").and_then(Value::as_f64))
        .collect();
    if prices.len() == generated.len() {
        Cost::Usd((prices.iter().sum::<f64>() * 100.0).round() / 100.0)
    } else {
        Cost::Unavailable
    }
}

fn violations(plan: &Value) -> Vec<String> {
    array(
        plan.get("hard_no_audit").unwrap_or(&Value::Null),
        "violations",
    )
    .iter()
    .map(|v| {
        let detail = str_at(v, "detail");
        if detail.is_empty() {
            str_at(v, "rule")
        } else {
            detail
        }
        .to_string()
    })
    .collect()
}

impl PlanCard {
    pub fn from_json(plan: &Value) -> Self {
        let takes = if array(plan, "selected_takes").is_empty() {
            array(plan, "cut_list")
        } else {
            array(plan, "selected_takes")
        };
        let audit_blocked = plan
            .get("hard_no_audit")
            .and_then(|a| a.get("passed"))
            .and_then(Value::as_bool)
            == Some(false);
        let slots = array(plan, "b_roll_slots");
        Self {
            plan_id: str_field(plan, "edit_plan_id"),
            project_id: str_field(plan, "project_id"),
            plan_hash: str_field(plan, "plan_hash"),
            state: str_field(plan, "state"),
            revision: u64_field(plan, "revision"),
            phase: phase(plan),
            taken: takes.iter().map(|take| !is_dropped(take)).collect(),
            cuts: array(plan, "cut_list").iter().map(cut_row).collect(),
            shorts: array(plan, "proposed_shorts")
                .iter()
                .map(short_row)
                .collect(),
            chapters: array(plan, "chapter_markers")
                .iter()
                .map(|c| (u64_field(c, "at_us"), str_field(c, "label")))
                .collect(),
            broll_slots: slots.len(),
            cost: cost_of(slots),
            audit_blocked,
            violations: violations(plan),
        }
    }

    pub fn takes_kept(&self) -> usize {
        self.taken.iter().filter(|kept| **kept).count()
    }

    pub fn takes_total(&self) -> usize {
        self.taken.len()
    }

    pub fn runtime_us(&self) -> u64 {
        self.cuts
            .iter()
            .filter(|cut| cut.kept)
            .map(|cut| cut.out_us.saturating_sub(cut.in_us))
            .sum()
    }

    pub fn shorts_on(&self) -> usize {
        self.shorts.iter().filter(|short| short.enabled).count()
    }

    pub fn rows(&self) -> Vec<PlanRow> {
        (0..self.cuts.len())
            .map(PlanRow::Cut)
            .chain((0..self.shorts.len()).map(PlanRow::Short))
            .collect()
    }

    /// The daemon's own change for switching one row the other way.
    pub fn toggle_change(&self, row: PlanRow) -> Value {
        match row {
            PlanRow::Cut(i) => {
                let cut = &self.cuts[i];
                let action = if cut.kept { "drop" } else { "keep" };
                json!({ "op": "update_cut", "segment_id": cut.segment_id, "action": action })
            }
            PlanRow::Short(i) => {
                let short = &self.shorts[i];
                json!({ "op": "toggle_short", "short_id": short.short_id, "enabled": !short.enabled })
            }
        }
    }
}

fn cut_row(cut: &Value) -> CutRow {
    CutRow {
        segment_id: str_field(cut, "segment_id"),
        kept: !is_dropped(cut),
        in_us: u64_field(cut, "timeline_in_us"),
        out_us: u64_field(cut, "timeline_out_us"),
        reason: str_field(cut, "reason"),
    }
}

fn short_row(short: &Value) -> ShortRow {
    ShortRow {
        short_id: str_field(short, "short_id"),
        hook: str_field(short, "hook_text"),
        start_us: u64_field(short, "start_us"),
        end_us: u64_field(short, "end_us"),
        aspect: str_field(short, "aspect"),
        enabled: short.get("enabled").and_then(Value::as_bool) != Some(false),
        platforms: array(short, "target_platforms")
            .iter()
            .filter_map(|p| p.as_str().map(str::to_string))
            .collect(),
    }
}

/// The first clip's source file. The daemon keys `assets` by id and lists
/// clips on tracks; an array of assets is read too.
fn first_asset_path(project: &Value) -> Option<&str> {
    let assets = project.get("assets")?;
    let by_clip = project
        .pointer("/tracks/0/clips/0/asset")
        .and_then(Value::as_str)
        .and_then(|id| assets.get(id));
    let any = match assets {
        Value::Object(map) => map.values().next(),
        Value::Array(list) => list.first(),
        _ => None,
    };
    by_clip.or(any)?.get("path")?.as_str()
}

/// The file stem a render is named after: the project's first clip.
pub fn project_stem(project: &Value) -> String {
    let first = first_asset_path(project)
        .or_else(|| project.get("name").and_then(Value::as_str))
        .unwrap_or("video");
    let file = first.rsplit('/').next().unwrap_or("video");
    let base = file.rsplit_once('.').map_or(file, |(name, _)| name);
    let cleaned = base
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if cleaned.is_empty() {
        "video".to_string()
    } else {
        cleaned
    }
}

fn base36(mut n: u64) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if n == 0 {
        return "0".to_string();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8_lossy(&out).into_owned()
}

/// `renders/<clip>-draft-480p-<tag>.mp4` or `renders/<clip>-final-<tag>.mp4`.
pub fn plan_output_path(project: &Value, is_final: bool, now_secs: u64) -> String {
    let label = if is_final { "final" } else { "draft-480p" };
    format!(
        "renders/{}-{label}-{}.mp4",
        project_stem(project),
        base36(now_secs)
    )
}

/// A 480p test render is 854 wide for landscape and 480 wide for vertical.
pub fn draft_options(project: &Value) -> Value {
    let width = project
        .pointer("/canvas/width")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let height = project
        .pointer("/canvas/height")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let preview = if height > width { 480 } else { 854 };
    json!({ "hw": "auto", "preview_max_width": preview })
}

/// `m:ss`, the same clock the Desktop shows.
pub fn clock(us: u64) -> String {
    let total = (us + 500_000) / 1_000_000;
    format!("{}:{:02}", total / 60, total % 60)
}
