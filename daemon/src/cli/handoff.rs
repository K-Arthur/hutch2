use std::sync::Arc;

use hutch_daemon::bots::handoff::{self, HandoffDeclaration};
use hutch_daemon::json::{self, Json};
use hutch_daemon::provider::{Router, SystemCredentials, SystemHttp};
use hutch_daemon::store::Store;
use hutch_daemon::supervisor::paths;

use super::options::Options;

const HELP: &str = "hutch-daemon handoff

  --chat FILE --bot ID --task TEXT --item ID [--item ID ...]
        [--from-chat ID] [--app-data PATH] [--json]
      Resolve the declared items from the main chat, run the job chat as the
      named bot with exactly those items as volatile context, print the
      hand-off view (what was passed) and the run outcome as JSON.";

pub fn run(args: &[String]) -> Result<(), String> {
    if args
        .first()
        .is_some_and(|value| matches!(value.as_str(), "help" | "--help" | "-h"))
    {
        println!("{HELP}");
        return Ok(());
    }
    let options = Options::parse(args)?;
    let app_data = options.app_data()?;
    let chat_file = options.value("chat").ok_or("--chat is required")?;
    let bot_id = options.value("bot").ok_or("--bot is required")?;
    let task = options.value("task").ok_or("--task is required")?;
    let text = std::fs::read_to_string(chat_file)
        .map_err(|error| format!("cannot read {chat_file}: {error}"))?;
    let chat_value =
        json::parse(&text).map_err(|error| format!("invalid JSON in {chat_file}: {error}"))?;
    let main_chat = handoff::parse_chat(&chat_value)?;
    let from_chat = options
        .value("from-chat")
        .unwrap_or(&main_chat.chat_id)
        .to_string();
    let declaration = HandoffDeclaration {
        from_chat,
        to_bot: bot_id.to_string(),
        task: task.to_string(),
        item_ids: options
            .values("item")
            .into_iter()
            .map(str::to_string)
            .collect(),
    };
    let (request, handoff) = handoff::build_request(&main_chat, &declaration)?;
    let store = Arc::new(
        Store::open(paths::transcript_path(&app_data)).map_err(|error| error.to_string())?,
    );
    let credentials = Arc::new(SystemCredentials::for_app_data(&app_data));
    let router = Router::new(app_data, store, Arc::new(SystemHttp), credentials);
    let outcome = router.run_task(request).map_err(|error| error.message)?;
    let result = Json::object(vec![
        ("handoff", handoff.to_json()),
        ("run", outcome.to_json()),
    ]);
    println!("{result}");
    Ok(())
}
