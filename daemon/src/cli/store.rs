use std::path::{Path, PathBuf};

use hutch_daemon::json::Json;
use hutch_daemon::store::{Rollup, RunDetail, RunView, Store, replay_s0_4};
use hutch_daemon::supervisor::paths;

use super::options::Options;

pub fn runs(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let store = open_store(&options)?;
    let state = options.value("state");
    let limit = options.u64("limit", 50)? as usize;
    let mut runs = store.runs().map_err(|error| error.to_string())?;
    if let Some(state) = state {
        runs.retain(|run| run.state == state);
    }
    runs.truncate(limit);
    if options.flag("json") {
        println!(
            "{}",
            Json::Array(runs.iter().map(RunView::to_json).collect())
        );
        return Ok(());
    }
    for run in &runs {
        println!(
            "{} state={} cost={} events={} session={}",
            run.run_id,
            run.state,
            usd(run.cost.spent_usd()),
            run.event_cursor,
            run.session_id.as_deref().unwrap_or("-")
        );
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let run_id = options
        .value("run-id")
        .ok_or("--run-id is required for run")?;
    let store = open_store(&options)?;
    let detail = store
        .run(run_id)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("unknown run: {run_id}"))?;
    if options.flag("json") {
        println!("{}", detail.to_json());
        return Ok(());
    }
    print_run_detail(&detail);
    Ok(())
}

pub fn rollups(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let store = open_store(&options)?;
    let rollups = store.rollups().map_err(|error| error.to_string())?;
    let selected = select_rollup(&rollups, &options)?;
    if options.flag("json") {
        match selected {
            Some(rollup) => println!("{}", rollup.to_json()),
            None => println!("{}", rollups.to_json()),
        }
        return Ok(());
    }
    match selected {
        Some(rollup) => print_rollup(rollup),
        None => {
            for rollup in rollups
                .runs
                .iter()
                .chain(rollups.days.iter())
                .chain(rollups.bots.iter())
            {
                print_rollup(rollup);
            }
        }
    }
    Ok(())
}

fn print_rollup(rollup: &Rollup) {
    println!(
        "{} {} spent={} priced_tokens={} unpriced_tokens={} pricing_available={}",
        rollup.scope,
        rollup.scope_id,
        usd(rollup.total.spent_usd()),
        rollup.total.priced_tokens,
        rollup.total.unpriced_tokens,
        rollup.total.pricing_available()
    );
}

pub fn replay(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let fixture = options
        .value("fixture")
        .ok_or("--fixture is required for replay")?;
    let temporary = options.value("app-data").is_none();
    let root = match options.value("app-data") {
        Some(path) => PathBuf::from(path),
        None => std::env::temp_dir().join(format!(
            "hutch-s1-4-replay-{}-{}",
            std::process::id(),
            hutch_daemon::time::unix_millis()
        )),
    };
    std::fs::create_dir_all(&root).map_err(|error| format!("create replay directory: {error}"))?;
    let outcome = replay_into(Path::new(fixture), &paths::transcript_path(&root), &options);
    if temporary {
        let _ = std::fs::remove_dir_all(&root);
    }
    outcome
}

fn replay_into(fixture: &Path, store_path: &Path, options: &Options) -> Result<(), String> {
    let store = Store::open(store_path).map_err(|error| error.to_string())?;
    let report = replay_s0_4(&store, fixture).map_err(|error| error.to_string())?;
    if options.flag("json") {
        println!("{}", report.to_json());
    } else {
        println!(
            "input={} stored={} events={} unmapped={} flagged={}",
            report.input_records,
            report.stored_records,
            report.events,
            report.unmapped,
            report.flagged_unmapped
        );
        println!(
            "computed_usd={} expected={} rollup_match={}",
            pretty(report.computed_usd),
            pretty(Some(report.expected_computed_usd)),
            report.rollup_matches
        );
        println!(
            "model_level_usd={} provider_usd={}",
            pretty(Some(report.model_level_usd)),
            pretty(Some(report.provider_usd))
        );
        for (run_id, total) in &report.run_totals {
            println!("run {} computed_usd={}", run_id, pretty(*total));
        }
        for (scope, values) in [("day", &report.rollup_days), ("bot", &report.rollup_bots)] {
            for (scope_id, total) in values {
                println!("{scope} {} spent_usd={}", scope_id, pretty(*total));
            }
        }
        println!(
            "joins: run_ends={} tool_calls={} approvals={} receipts={}",
            report.run_ends,
            report.tool_calls_joined,
            report.approvals_joined,
            report.receipts_joined
        );
        println!("passed={}", report.passed());
    }
    if report.passed() {
        Ok(())
    } else {
        Err("S0.4 replay checks failed".to_string())
    }
}

fn open_store(options: &Options) -> Result<Store, String> {
    let app_data = options.app_data()?;
    Store::open(paths::transcript_path(&app_data)).map_err(|error| error.to_string())
}

fn select_rollup<'a>(
    rollups: &'a hutch_daemon::store::RollupSet,
    options: &Options,
) -> Result<Option<&'a Rollup>, String> {
    let mut selected: Option<&Rollup> = None;
    if let Some(run_id) = options.value("run-id") {
        selected = rollups.runs.iter().find(|rollup| rollup.scope_id == run_id);
        if selected.is_none() {
            return Err(format!("unknown run rollup: {run_id}"));
        }
    }
    if let Some(day) = options.value("day") {
        selected = rollups.days.iter().find(|rollup| rollup.scope_id == day);
        if selected.is_none() {
            return Err(format!("no cost rollup for day {day}"));
        }
    }
    if let Some(bot) = options.value("bot") {
        selected = rollups.bots.iter().find(|rollup| rollup.scope_id == bot);
        if selected.is_none() {
            return Err(format!("no cost rollup for bot {bot}"));
        }
    }
    Ok(selected)
}

fn print_run_detail(detail: &RunDetail) {
    let run = &detail.run;
    println!(
        "{} state={} terminal={} cost={} cost_known={}",
        run.run_id,
        run.state,
        run.terminal,
        usd(run.cost.spent_usd()),
        run.cost.pricing_available()
    );
    println!(
        "prompt={} bot={} backend={} model={} provider={}",
        truncate(&run.prompt, 100),
        run.bot_id,
        run.backend,
        run.model.as_deref().unwrap_or("-"),
        run.provider.as_deref().unwrap_or("-")
    );
    println!(
        "created_at={} ended_at={} stop_reason={} event_cursor={}",
        run.created_at,
        run.ended_at.as_deref().unwrap_or("-"),
        run.stop_reason.as_deref().unwrap_or("-"),
        run.event_cursor
    );
    println!(
        "events={} unmapped={} tool_calls={}",
        detail.events.len(),
        detail.unmapped.len(),
        detail.tool_calls.len()
    );
    for call in &detail.tool_calls {
        let approval = call
            .approval
            .as_ref()
            .map(|approval| {
                format!(
                    "{}:{}",
                    approval.decision.as_deref().unwrap_or("pending"),
                    approval.approval_id
                )
            })
            .unwrap_or_else(|| "-".to_string());
        let receipt = call
            .receipt
            .as_ref()
            .map(|receipt| format!("{}:{}", receipt.kind, receipt.outcome))
            .unwrap_or_else(|| "-".to_string());
        println!(
            "tool {} {} seq={} approval={} receipt={}",
            call.tool_name, call.tool_call_id, call.proposed_run_seq, approval, receipt
        );
    }
}

fn usd(value: Option<f64>) -> String {
    match value {
        Some(value) => format!("${value:.8}"),
        None => "unknown".to_string(),
    }
}

fn pretty(value: Option<f64>) -> String {
    match value {
        Some(value) => format!("{value:.12}"),
        None => "unknown".to_string(),
    }
}

fn truncate(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut truncated: String = text.chars().take(limit).collect();
    truncated.push_str("...");
    truncated
}
