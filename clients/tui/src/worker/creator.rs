//! Lazy worker handlers for Creator Studio. Never polls in the background:
//! refreshes only on explicit user command, and opens `/v1/media/events` SSE
//! only while viewing active render jobs.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::{Value, json};

use crate::api_creator;
use crate::channel::DaemonClient;
use crate::events::{AppEvent, WorkerCommand};
use crate::model::Problem;
use crate::sse::{SseEvent, pump_events};
use crate::work::creator::{CreatorJob, CreatorQueueItem, CreatorSnapshot, CreatorWorkflow};

use super::poll::WorkerState;

#[derive(Default)]
pub(super) struct CreatorWorkerState {
    stop: Option<Arc<AtomicBool>>,
    handle: Option<JoinHandle<()>>,
}

pub(super) fn handle(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    work: &mut WorkerState,
    command: &WorkerCommand,
) -> bool {
    match command {
        WorkerCommand::CreatorRefresh => refresh(client, tx),
        WorkerCommand::CreatorStreamStart { after } => {
            start_stream(client.clone(), tx.clone(), &mut work.creator, *after);
        }
        WorkerCommand::CreatorStreamStop => stop_stream(&mut work.creator),
        _ => return handle_action(client, tx, command),
    }
    true
}

fn handle_action(client: &DaemonClient, tx: &Sender<AppEvent>, command: &WorkerCommand) -> bool {
    match command {
        WorkerCommand::CreatorCancelJob { job_id } => {
            let res = api_creator::cancel_job(client, job_id)
                .map(|_| format!("cancel requested for render job {job_id}"));
            send_action_and_refresh(client, tx, res);
        }
        WorkerCommand::CreatorApproveItem {
            plan_id,
            item_id,
            approved,
        } => {
            let label = if *approved { "approved" } else { "denied" };
            let res = api_creator::approve_item(client, plan_id, item_id, *approved)
                .map(|_| format!("{label} {item_id}"));
            send_action_and_refresh(client, tx, res);
        }
        WorkerCommand::CreatorDraftItem { plan_id, item_id } => {
            let res = api_creator::draft_item(client, plan_id, item_id)
                .map(|_| format!("reverted {item_id} to draft"));
            send_action_and_refresh(client, tx, res);
        }
        WorkerCommand::CreatorCancelDraft { plan_id, item_id } => {
            let res = api_creator::delete_item(client, plan_id, item_id)
                .map(|_| format!("cancelled draft {item_id}"));
            send_action_and_refresh(client, tx, res);
        }
        WorkerCommand::CreatorExportItem { plan_id, item_id } => {
            let res = api_creator::export_item(client, plan_id, item_id).map(|val| {
                let dir = val
                    .get("bundle_dir")
                    .and_then(Value::as_str)
                    .unwrap_or("exports");
                format!("exported bundle to {dir}")
            });
            let _ = tx.send(AppEvent::CreatorAction(res));
        }
        WorkerCommand::CreatorRunWorkflow {
            template,
            campaign,
            start,
        } => {
            let res = api_creator::run_workflow(client, template, campaign, start)
                .map(|_| format!("workflow {template} created plan '{campaign}'"));
            send_action_and_refresh(client, tx, res);
        }
        _ => return false,
    }
    true
}

fn send_action_and_refresh(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    result: Result<String, Problem>,
) {
    let _ = tx.send(AppEvent::CreatorAction(result));
    refresh(client, tx);
}

fn refresh(client: &DaemonClient, tx: &Sender<AppEvent>) {
    let result = load_snapshot(client);
    let _ = tx.send(AppEvent::CreatorSnapshot(result));
}

fn load_snapshot(client: &DaemonClient) -> Result<CreatorSnapshot, Problem> {
    let jobs_val = api_creator::fetch_jobs(client)?;
    let jobs = extract_array(&jobs_val, "jobs")
        .iter()
        .map(CreatorJob::from_json)
        .collect();
    let project_count = api_creator::fetch_projects(client)
        .map(|val| extract_array(&val, "projects").len())
        .unwrap_or(0);
    let overview = api_creator::fetch_studio_overview(client)?;
    let queue = collect_queue(&overview);
    let workflows = extract_array(&overview, "workflows")
        .iter()
        .map(CreatorWorkflow::from_json)
        .collect();
    Ok(CreatorSnapshot {
        jobs,
        queue,
        workflows,
        project_count,
    })
}

fn collect_queue(overview: &Value) -> Vec<CreatorQueueItem> {
    let mut items = Vec::new();
    for plan in extract_array(overview, "plans") {
        let plan_id = plan.get("plan_id").and_then(Value::as_str).unwrap_or("");
        let campaign = plan
            .get("campaign")
            .and_then(|c| c.get("name"))
            .and_then(Value::as_str)
            .unwrap_or(plan_id);
        for item in extract_array(plan, "items") {
            items.push(CreatorQueueItem::from_json(plan_id, campaign, item));
        }
    }
    items.sort_by(|a, b| a.scheduled_for.cmp(&b.scheduled_for));
    items
}

fn extract_array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    if let Some(arr) = value.as_array() {
        arr.as_slice()
    } else {
        value
            .get(key)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
}

fn start_stream(
    client: DaemonClient,
    tx: Sender<AppEvent>,
    state: &mut CreatorWorkerState,
    after: u64,
) {
    stop_stream(state);
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let handle = thread::spawn(move || {
        let mut on_event = |event: SseEvent| match event {
            SseEvent::Media { name, data } => {
                let _ = tx.send(AppEvent::CreatorMediaEvent { name, data });
            }
            SseEvent::Voice { .. } | SseEvent::Record(_) | SseEvent::State(_) => {}
        };
        match api_creator::open_media_stream(&client, after, Duration::from_secs(2)) {
            Ok(mut stream) => {
                let err = pump_events(&mut stream, &thread_stop, &mut on_event).err();
                if let Some(message) = err
                    && !thread_stop.load(Ordering::SeqCst)
                {
                    let _ = tx.send(AppEvent::CreatorMediaEvent {
                        name: "media.transport".to_string(),
                        data: json!({ "message": message }),
                    });
                }
            }
            Err(problem) => {
                if !thread_stop.load(Ordering::SeqCst) {
                    let _ = tx.send(AppEvent::CreatorMediaEvent {
                        name: "media.transport".to_string(),
                        data: json!({ "message": problem.text() }),
                    });
                }
            }
        }
    });
    state.stop = Some(stop);
    state.handle = Some(handle);
}

fn stop_stream(state: &mut CreatorWorkerState) {
    if let Some(stop) = state.stop.take() {
        stop.store(true, Ordering::SeqCst);
    }
    if let Some(handle) = state.handle.take() {
        let _ = handle.join();
    }
}

pub(super) fn shutdown(state: &mut CreatorWorkerState) {
    stop_stream(state);
}
