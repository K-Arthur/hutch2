//! Worker side of the Creator plan, check and style panes. Every call here is
//! the answer to one key press or one slash command; nothing polls. An
//! approval is sent only for `PlanDecision::Approve*`, which the screen builds
//! only from the person's own key.

use std::sync::mpsc::Sender;

use serde_json::{Value, json};

use crate::api_creator_plan as api;
use crate::channel::DaemonClient;
use crate::events::{AppEvent, WorkerCommand};
use crate::model::Problem;
use crate::work::creator_flow::{HardNoEdit, PlanDecision, PlanOutcome, PlanSnapshot};
use crate::work::creator_plan::{PlanCard, draft_options, plan_output_path, project_stem};
use crate::work::creator_qc::QcCard;
use crate::work::creator_style::{
    StyleCard, default_profile, remove_hard_no, set_severity, with_hard_no,
};
use crate::work::time::now_secs;

pub(super) fn handle(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    command: &WorkerCommand,
) -> bool {
    let outcome = match command {
        WorkerCommand::CreatorPlanRefresh => {
            refresh(client, tx);
            return true;
        }
        WorkerCommand::CreatorPlanDecide {
            plan_id,
            project_id,
            kind,
        } => decide(client, plan_id, project_id, *kind),
        WorkerCommand::CreatorPlanRevise {
            plan_id,
            base_plan_hash,
            change,
        } => revise_plan(client, plan_id, base_plan_hash, change),
        WorkerCommand::CreatorDeliveryCheck { path, job_id } => check(client, path, job_id),
        WorkerCommand::CreatorQcResolve {
            qc_id,
            finding_id,
            resolution,
            synthetic,
        } => resolve(client, qc_id, finding_id, resolution, *synthetic),
        WorkerCommand::CreatorNleExport {
            project_id,
            plan_id,
            qc_id,
            formats,
        } => export_nle(client, project_id, plan_id, qc_id, formats),
        WorkerCommand::CreatorQueueDrafts { path } => queue_drafts(client, path),
        WorkerCommand::CreatorHardNo { edit } => edit_hard_no(client, edit),
        _ => return false,
    };
    let _ = tx.send(AppEvent::CreatorPlanOutcome(outcome));
    if changes_plan_or_style(command) {
        refresh(client, tx);
    }
    true
}

fn changes_plan_or_style(command: &WorkerCommand) -> bool {
    matches!(
        command,
        WorkerCommand::CreatorPlanDecide { .. }
            | WorkerCommand::CreatorPlanRevise { .. }
            | WorkerCommand::CreatorHardNo { .. }
    )
}

fn problem(code: &str, message: impl Into<String>) -> Problem {
    Problem::new(0, code, message.into())
}

fn refresh(client: &DaemonClient, tx: &Sender<AppEvent>) {
    let _ = tx.send(AppEvent::CreatorPlanSnapshot(Ok(load_snapshot(client))));
}

/// Plans and the saved style are read separately: if one cannot be read the
/// other is still shown, and the failure is listed, never hidden.
fn load_snapshot(client: &DaemonClient) -> PlanSnapshot {
    let mut snapshot = PlanSnapshot::default();
    match api::list_plans(client) {
        Ok(list) => {
            snapshot.plans = list.as_array().map_or_else(Vec::new, |all| {
                all.iter().map(PlanCard::from_json).collect()
            });
        }
        Err(error) => snapshot
            .errors
            .push(format!("edit plans: {}", error.text())),
    }
    match api::list_styles(client) {
        Ok(list) => snapshot.style = pick_style(&list).map(StyleCard::from_json),
        Err(error) => snapshot.errors.push(format!("style: {}", error.text())),
    }
    snapshot
}

fn pick_style(list: &Value) -> Option<&Value> {
    let all = list.as_array()?;
    all.iter()
        .find(|p| p.get("profile_id").and_then(Value::as_str) == Some("style_default"))
        .or_else(|| all.first())
}

fn decide(
    client: &DaemonClient,
    plan_id: &str,
    project_id: &str,
    kind: PlanDecision,
) -> Result<PlanOutcome, Problem> {
    match kind {
        PlanDecision::Reject => {
            api::approve(client, plan_id, false)?;
            Ok(PlanOutcome::Notice("plan rejected, nothing was cut".into()))
        }
        PlanDecision::ApproveDraft | PlanDecision::ApproveFinal => {
            api::approve(client, plan_id, true)?;
            render(
                client,
                plan_id,
                project_id,
                kind == PlanDecision::ApproveFinal,
                "plan approved",
            )
        }
        PlanDecision::RenderDraft => render(client, plan_id, project_id, false, "render"),
        PlanDecision::RenderFinal => render(client, plan_id, project_id, true, "render"),
    }
}

fn render(
    client: &DaemonClient,
    plan_id: &str,
    project_id: &str,
    is_final: bool,
    lead: &str,
) -> Result<PlanOutcome, Problem> {
    let project = api::get_project(client, project_id)?;
    let output = plan_output_path(&project, is_final, now_secs().max(0) as u64);
    let options = if is_final {
        json!({ "hw": "auto" })
    } else {
        draft_options(&project)
    };
    let started = api::cut_and_render(client, plan_id, &output, &options)?;
    let job_id = started
        .pointer("/job/job_id")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            problem(
                "bad_reply",
                "the daemon started a render but gave no job id",
            )
        })?;
    let what = if is_final {
        "final render started"
    } else {
        "draft render at 480p started"
    };
    Ok(PlanOutcome::Rendering {
        job_id: job_id.to_string(),
        notice: format!("{lead}: {what}"),
    })
}

fn revise_plan(
    client: &DaemonClient,
    plan_id: &str,
    base_plan_hash: &str,
    change: &Value,
) -> Result<PlanOutcome, Problem> {
    let result = api::revise(client, plan_id, base_plan_hash, change)?;
    let n = result
        .pointer("/diff/affected_segments")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let render = match n {
        0 => "no video needs to re-render".to_string(),
        1 => "1 segment will re-render".to_string(),
        n => format!("{n} segments will re-render"),
    };
    Ok(PlanOutcome::Notice(format!(
        "plan updated: {render}, waiting for your approval"
    )))
}

/// Whether the finished render holds generated media. Not knowing is not "no".
fn synthetic_of(client: &DaemonClient, job_id: &str) -> Option<bool> {
    if job_id.is_empty() {
        return None;
    }
    let jobs = crate::api_creator::fetch_jobs(client).ok()?;
    let all = jobs
        .as_array()
        .or_else(|| jobs.get("jobs").and_then(Value::as_array))?;
    all.iter()
        .find(|job| job.get("job_id").and_then(Value::as_str) == Some(job_id))?
        .pointer("/summary/contains_synthetic_media")?
        .as_bool()
}

fn check(client: &DaemonClient, path: &str, job_id: &str) -> Result<PlanOutcome, Problem> {
    let report = api::delivery_check(client, path)?;
    let card = QcCard::from_report(&report, synthetic_of(client, job_id));
    let notice = if card.ready {
        "delivery check passed".to_string()
    } else {
        "delivery check found things to look at".to_string()
    };
    Ok(PlanOutcome::Checked { card, notice })
}

fn resolve(
    client: &DaemonClient,
    qc_id: &str,
    finding_id: &str,
    resolution: &str,
    synthetic: Option<bool>,
) -> Result<PlanOutcome, Problem> {
    api::resolve_finding(client, qc_id, finding_id, resolution)?;
    let report = api::get_qc(client, qc_id)?;
    Ok(PlanOutcome::Checked {
        card: QcCard::from_report(&report, synthetic),
        notice: "decision saved".into(),
    })
}

fn export_nle(
    client: &DaemonClient,
    project_id: &str,
    plan_id: &str,
    qc_id: &str,
    formats: &[String],
) -> Result<PlanOutcome, Problem> {
    let project = api::get_project(client, project_id)?;
    let mut body = json!({ "output_dir": format!("exports/nle/{}", project_stem(&project)) });
    if !formats.is_empty() {
        body["formats"] = json!(formats);
    }
    if !plan_id.is_empty() {
        body["edit_plan_id"] = json!(plan_id);
    }
    if !qc_id.is_empty() {
        body["qc_id"] = json!(qc_id);
    }
    let result = api::export_nle(client, project_id, &body)?;
    let files = result
        .get("formats")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let dir = result
        .get("output_dir")
        .and_then(Value::as_str)
        .unwrap_or("exports/nle");
    let noun = if files == 1 {
        "timeline file"
    } else {
        "timeline files"
    };
    Ok(PlanOutcome::Notice(format!(
        "NLE export: {files} {noun} and a cut report in {dir}"
    )))
}

/// Drafts only: a dry run for YouTube and Instagram, an inbox draft for
/// TikTok. Nothing here submits, schedules or publishes.
const DRAFTS: [(&str, &str); 3] = [
    ("youtube_short", "dry_run"),
    ("instagram_reel", "dry_run"),
    ("tiktok_video", "inbox"),
];

fn queue_drafts(client: &DaemonClient, path: &str) -> Result<PlanOutcome, Problem> {
    let file = path.rsplit('/').next().unwrap_or(path);
    let plan = api::create_studio_plan(client, &format!("Drafts: {file}"))?;
    let plan_id = plan.get("plan_id").and_then(Value::as_str).ok_or_else(|| {
        problem(
            "bad_reply",
            "the daemon made a Studio plan but gave no plan id",
        )
    })?;
    for (done, (platform, mode)) in DRAFTS.iter().enumerate() {
        let item = json!({
            "platform": platform,
            "publish_mode": mode,
            "copy": { "title": file, "description": "" },
            "media": { "path": path }
        });
        api::add_studio_item(client, plan_id, &item).map_err(|error| {
            problem(
                "drafts_incomplete",
                format!("queued {done} of 3 drafts: {}", error.text()),
            )
        })?;
    }
    Ok(PlanOutcome::Notice(
        "3 drafts queued in your calendar, waiting for your approval".into(),
    ))
}

fn edit_hard_no(client: &DaemonClient, edit: &HardNoEdit) -> Result<PlanOutcome, Problem> {
    let styles = api::list_styles(client)?;
    let existing = pick_style(&styles).cloned();
    let existing_id = existing
        .as_ref()
        .and_then(|p| p.get("profile_id"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let mut profile = existing.unwrap_or_else(default_profile);
    match edit {
        HardNoEdit::Add { rule, severity } => with_hard_no(&mut profile, rule, severity),
        HardNoEdit::Remove { rule } => remove_hard_no(&mut profile, rule),
        HardNoEdit::Severity { rule, severity } => set_severity(&mut profile, rule, severity),
    }
    .map_err(|message| problem("invalid_rule", message))?;
    let saved = api::save_style(client, existing_id.as_deref(), &profile)?;
    let id = saved
        .get("profile_id")
        .and_then(Value::as_str)
        .unwrap_or("style_default");
    let confirmed = api::confirm_style(client, id)?;
    let card = StyleCard::from_json(&confirmed);
    let notice = format!("saved as v{} and confirmed", card.version);
    Ok(PlanOutcome::Style { card, notice })
}
