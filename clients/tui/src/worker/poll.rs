use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use crate::api;
use crate::api_work;
use crate::channel::DaemonClient;
use crate::events::AppEvent;
use crate::model::{RunDetail, RunSummary, SetupView};
use crate::work::approval::ApprovalView;
use crate::work::rules::StandingRule;

use super::latest_main_run;

const POLL_INTERVAL: Duration = Duration::from_secs(1);
const RUNS_INTERVAL: Duration = Duration::from_secs(2);
const DETAIL_INTERVAL: Duration = Duration::from_secs(2);

pub(super) struct WorkerState {
    pub(super) stops: Vec<Arc<AtomicBool>>,
    last_status: Option<crate::model::DaemonStatus>,
    last_status_error: Option<String>,
    last_setup: Option<SetupView>,
    last_setup_error: Option<String>,
    last_approvals: Option<Vec<ApprovalView>>,
    last_approvals_error: Option<String>,
    last_rules: Option<Vec<StandingRule>>,
    last_rules_error: Option<String>,
    last_runs: Option<Vec<RunSummary>>,
    last_runs_error: Option<String>,
    pub(super) tracked_private: Option<String>,
    detail_markers: BTreeMap<String, (u32, String, bool, Option<String>)>,
    next_poll: Instant,
    next_runs: Instant,
    next_details: Instant,
}

impl WorkerState {
    pub(super) fn new() -> Self {
        let now = Instant::now();
        Self {
            stops: Vec::new(),
            last_status: None,
            last_status_error: None,
            last_setup: None,
            last_setup_error: None,
            last_approvals: None,
            last_approvals_error: None,
            last_rules: None,
            last_rules_error: None,
            last_runs: None,
            last_runs_error: None,
            tracked_private: None,
            detail_markers: BTreeMap::new(),
            next_poll: now + POLL_INTERVAL,
            next_runs: now,
            next_details: now,
        }
    }

    pub(super) fn poll_due(&self) -> bool {
        Instant::now() >= self.next_poll
    }

    pub(super) fn schedule_next(&mut self) {
        self.next_poll = Instant::now() + POLL_INTERVAL;
    }

    pub(super) fn next_poll(&self) -> Instant {
        self.next_poll
    }
}

pub(super) fn poll_tick(client: &DaemonClient, tx: &Sender<AppEvent>, work: &mut WorkerState) {
    poll_status(client, tx, work);
    poll_setup(client, tx, work);
    let approvals_changed = refresh_approvals(client, tx, work);
    refresh_rules(client, tx, work);
    if Instant::now() >= work.next_runs {
        refresh_runs(client, tx, work);
        work.next_runs = Instant::now() + RUNS_INTERVAL;
    }
    if approvals_changed || Instant::now() >= work.next_details {
        refresh_details(client, tx, work, detail_ids(work));
        work.next_details = Instant::now() + DETAIL_INTERVAL;
    }
}

fn poll_status(client: &DaemonClient, tx: &Sender<AppEvent>, work: &mut WorkerState) {
    match api::fetch_status(client) {
        Ok(status) => {
            work.last_status_error = None;
            if work.last_status.as_ref() != Some(&status) {
                work.last_status = Some(status.clone());
                let _ = tx.send(AppEvent::Status(Ok(status)));
            }
        }
        Err(problem) => {
            let text = problem.text();
            if work.last_status_error.as_deref() != Some(text.as_str()) {
                work.last_status_error = Some(text);
                let _ = tx.send(AppEvent::Status(Err(problem)));
            }
        }
    }
}

fn poll_setup(client: &DaemonClient, tx: &Sender<AppEvent>, work: &mut WorkerState) {
    match api::fetch_setup(client) {
        Ok(setup) => {
            work.last_setup_error = None;
            if work.last_setup.as_ref() != Some(&setup) {
                work.last_setup = Some(setup.clone());
                let _ = tx.send(AppEvent::Setup(Ok(setup)));
            }
        }
        Err(problem) => {
            let text = problem.text();
            if work.last_setup_error.as_deref() != Some(text.as_str()) {
                work.last_setup_error = Some(text);
                let _ = tx.send(AppEvent::Setup(Err(problem)));
            }
        }
    }
}

pub(super) fn refresh_setup_state(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    work: &mut WorkerState,
) {
    poll_setup(client, tx, work);
    let _ = tx.send(AppEvent::DefaultBot(api::fetch_default_bot(client)));
    let _ = tx.send(AppEvent::Bots(api::fetch_bots(client)));
    let _ = tx.send(AppEvent::Providers(api::fetch_providers(client)));
    let _ = tx.send(AppEvent::Status(api::fetch_status(client)));
}

pub(super) fn refresh_approvals(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    work: &mut WorkerState,
) -> bool {
    match api_work::fetch_approvals(client) {
        Ok(list) => {
            work.last_approvals_error = None;
            let changed = work.last_approvals.as_ref() != Some(&list);
            if changed {
                work.last_approvals = Some(list.clone());
                let _ = tx.send(AppEvent::Approvals(Ok(list)));
            }
            changed
        }
        Err(problem) => {
            let text = problem.text();
            if work.last_approvals_error.as_deref() != Some(text.as_str()) {
                work.last_approvals_error = Some(text);
                let _ = tx.send(AppEvent::Approvals(Err(problem)));
            }
            false
        }
    }
}

pub(super) fn refresh_rules(client: &DaemonClient, tx: &Sender<AppEvent>, work: &mut WorkerState) {
    match api_work::fetch_rules(client) {
        Ok(list) => {
            work.last_rules_error = None;
            if work.last_rules.as_ref() != Some(&list) {
                work.last_rules = Some(list.clone());
                let _ = tx.send(AppEvent::Rules(Ok(list)));
            }
        }
        Err(problem) => {
            let text = problem.text();
            if work.last_rules_error.as_deref() != Some(text.as_str()) {
                work.last_rules_error = Some(text);
                let _ = tx.send(AppEvent::Rules(Err(problem)));
            }
        }
    }
}

fn refresh_runs(client: &DaemonClient, tx: &Sender<AppEvent>, work: &mut WorkerState) {
    match api::fetch_runs(client, 200) {
        Ok(runs) => {
            work.last_runs_error = None;
            if work.last_runs.as_ref() != Some(&runs) {
                work.last_runs = Some(runs.clone());
                let _ = tx.send(AppEvent::Runs(Ok(runs)));
            }
        }
        Err(problem) => {
            let text = problem.text();
            if work.last_runs_error.as_deref() != Some(text.as_str()) {
                work.last_runs_error = Some(text);
                let _ = tx.send(AppEvent::Runs(Err(problem)));
            }
        }
    }
}

fn detail_ids(work: &WorkerState) -> Vec<String> {
    let mut ids = BTreeSet::new();
    if let Some(runs) = work.last_runs.as_ref() {
        if let Some(run) = latest_main_run(runs) {
            ids.insert(run.id.clone());
        }
        let today = api::today_utc();
        for run in runs.iter().filter(|run| api::is_today(run, &today)) {
            ids.insert(run.id.clone());
        }
        for run in runs.iter().take(8) {
            ids.insert(run.id.clone());
        }
    }
    if let Some(approvals) = work.last_approvals.as_ref() {
        for approval in approvals {
            if !approval.run_id.is_empty() {
                ids.insert(approval.run_id.clone());
            }
        }
    }
    if let Some(private_id) = work.tracked_private.as_ref() {
        ids.insert(private_id.clone());
    }
    ids.into_iter().collect()
}

pub(super) fn refresh_details(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    work: &mut WorkerState,
    ids: Vec<String>,
) {
    let mut changed = Vec::new();
    for run_id in ids {
        let result = api::fetch_detail(client, &run_id);
        if let Ok(detail) = &result
            && mark_detail(work, detail)
        {
            changed.push((run_id, result));
        } else if result.is_err() {
            changed.push((run_id, result));
        }
    }
    if !changed.is_empty() {
        let _ = tx.send(AppEvent::Details(changed));
    }
}

fn mark_detail(work: &mut WorkerState, detail: &RunDetail) -> bool {
    let marker = (
        detail.run.event_cursor,
        detail.run.state.clone(),
        detail.run.terminal,
        detail.run.pending_approval_id.clone(),
    );
    match work.detail_markers.get(&detail.run.id) {
        Some(previous) if previous == &marker => false,
        _ => {
            work.detail_markers.insert(detail.run.id.clone(), marker);
            true
        }
    }
}

pub(super) fn refresh_work(client: &DaemonClient, tx: &Sender<AppEvent>, work: &mut WorkerState) {
    refresh_approvals(client, tx, work);
    refresh_rules(client, tx, work);
    refresh_runs(client, tx, work);
    refresh_details(client, tx, work, detail_ids(work));
}

pub(super) fn refresh_all(client: &DaemonClient, tx: &Sender<AppEvent>, work: &mut WorkerState) {
    let _ = tx.send(AppEvent::Status(api::fetch_status(client)));
    poll_setup(client, tx, work);
    let _ = tx.send(AppEvent::DefaultBot(api::fetch_default_bot(client)));
    let _ = tx.send(AppEvent::Bots(api::fetch_bots(client)));
    let _ = tx.send(AppEvent::Providers(api::fetch_providers(client)));
    let caps = api::fetch_caps(client);
    let caps_snapshot = caps.as_ref().ok().cloned();
    let _ = tx.send(AppEvent::Caps(caps));
    let runs = api::fetch_runs(client, 200);
    let runs_snapshot = runs.as_ref().ok().cloned().unwrap_or_default();
    let _ = tx.send(AppEvent::Runs(runs));
    refresh_approvals(client, tx, work);
    refresh_rules(client, tx, work);
    if let Some(run) = latest_main_run(&runs_snapshot) {
        let result = api::fetch_detail(client, &run.id);
        let _ = tx.send(AppEvent::Detail(result));
    }
    let ids = detail_ids(work);
    refresh_details(client, tx, work, ids.clone());
    let details = collect_details(client, &ids);
    let summary = api_work::spend_summary(
        &runs_snapshot,
        &details,
        caps_snapshot.as_ref(),
        &api::today_utc(),
    );
    let _ = tx.send(AppEvent::Spend(Ok(summary)));
}

pub(super) fn refresh_spend(client: &DaemonClient, tx: &Sender<AppEvent>, work: &mut WorkerState) {
    let caps = api::fetch_caps(client);
    let caps_snapshot = caps.as_ref().ok().cloned();
    let _ = tx.send(AppEvent::Caps(caps));
    let runs = api::fetch_runs(client, 200);
    let runs_snapshot = runs.as_ref().ok().cloned().unwrap_or_default();
    let _ = tx.send(AppEvent::Runs(runs));
    let ids: Vec<String> = runs_snapshot.iter().map(|run| run.id.clone()).collect();
    refresh_details(client, tx, work, ids.clone());
    let details = collect_details(client, &ids);
    let summary = api_work::spend_summary(
        &runs_snapshot,
        &details,
        caps_snapshot.as_ref(),
        &api::today_utc(),
    );
    let _ = tx.send(AppEvent::Spend(Ok(summary)));
}

fn collect_details(client: &DaemonClient, ids: &[String]) -> BTreeMap<String, RunDetail> {
    let mut details = BTreeMap::new();
    for run_id in ids {
        if let Ok(detail) = api::fetch_detail(client, run_id) {
            details.insert(run_id.clone(), detail);
        }
    }
    details
}
