use std::sync::Arc;

use hutch_daemon::policy::PolicyGate;
use hutch_daemon::provider::SystemCredentials;
use hutch_daemon::provider::http::SystemHttp;
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::paths;
use hutch_daemon::websearch::{WebSearchHost, WebSearchInput};

use super::options::Options;

pub fn run(args: &[String]) -> Result<(), String> {
    if args
        .first()
        .is_some_and(|value| matches!(value.as_str(), "help" | "--help" | "-h"))
    {
        println!(
            "hutch-daemon websearch --run-id ID --skill ID --query TEXT [--max-results N] [--freshness pd|pw|pm|py] [--depth fast|balanced|deep] [--app-data PATH]\n  Invoke the configured search provider for a skill through policy and spend records."
        );
        return Ok(());
    }
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let run_id = options
        .value("run-id")
        .ok_or("--run-id is required for websearch")?;
    let skill = options
        .value("skill")
        .ok_or("--skill is required for websearch")?;
    let query = options
        .value("query")
        .ok_or("--query is required for websearch")?;
    let max_results = options.u64("max-results", 5)?;
    let freshness = options.value("freshness").map(str::to_string);
    let depth = options.value("depth").map(str::to_string);
    let store = Arc::new(
        Store::open(paths::transcript_path(&app_data)).map_err(|error| error.to_string())?,
    );
    let gate = Arc::new(PolicyGate::open(&app_data, Arc::clone(&store))?);
    let host = WebSearchHost::new(
        &app_data,
        store,
        gate,
        Arc::new(SystemHttp),
        Arc::new(SystemCredentials::for_app_data(&app_data)),
    );
    let result = host.invoke(
        run_id,
        skill,
        &WebSearchInput {
            query: query.to_string(),
            max_results: u32::try_from(max_results).unwrap_or(25),
            freshness,
            depth,
        },
    )?;
    println!("{}", result.to_json());
    Ok(())
}
