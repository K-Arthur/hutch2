use std::collections::HashMap;

use crate::api;
use crate::app::App;
use crate::model::RunSummary;
use crate::work::chats::Chat;
use crate::work::time::{format_rfc3339, now_secs, parse_rfc3339_secs};

#[derive(Clone, PartialEq, Eq)]
struct HistoryKey {
    chats_sig: u64,
    filter: String,
    today: i64,
}

pub(super) struct ChatMeta {
    pub(super) created_at: String,
    pub(super) cost_label: String,
}

#[derive(Default)]
pub(crate) struct HistoryCache {
    key: Option<HistoryKey>,
    pub(super) chats: Vec<Chat>,
    pub(super) metas: Vec<ChatMeta>,
    pub(super) rows: Vec<Row>,
    pub(super) chat_row: Vec<usize>,
}

fn filter_chats(app: &App) -> Vec<Chat> {
    let needle = app.work.history_filter.trim().to_lowercase();
    app.public_chats()
        .into_iter()
        .filter(|chat| {
            if needle.is_empty() {
                return true;
            }
            let bot_name = app
                .bot_by_id(&chat.bot_id)
                .map(|bot| bot.name.clone())
                .unwrap_or_default();
            let haystack = format!(
                "{} {} {} {}",
                bot_name,
                chat.title,
                crate::work::search::origin_label(&chat.origin),
                app.chat_state_text(chat)
            )
            .to_lowercase();
            haystack.contains(&needle)
        })
        .collect()
}

fn format_money(amount: f64) -> String {
    if amount == 0.0 {
        "$0.000".to_string()
    } else if amount < 1.0 {
        format!("${amount:.3}")
    } else {
        format!("${amount:.2}")
    }
}

fn chat_cost_label(chat: &Chat, runs: &HashMap<&str, &RunSummary>) -> String {
    if chat.run_ids.is_empty() {
        return "cost unknown".to_string();
    }
    let mut total = 0.0;
    for run_id in &chat.run_ids {
        let Some(run) = runs.get(run_id.as_str()) else {
            return "cost unknown".to_string();
        };
        if !run.cost.known {
            return "cost unknown".to_string();
        }
        let Some(amount) = run.cost.amount_usd else {
            return "cost unknown".to_string();
        };
        total += amount;
    }
    format_money(total)
}

fn chat_meta(chat: &Chat, runs: &HashMap<&str, &RunSummary>) -> ChatMeta {
    let created_at = chat
        .run_ids
        .iter()
        .filter_map(|run_id| runs.get(run_id.as_str()))
        .map(|run| run.created_at.clone())
        .max()
        .unwrap_or_default();
    ChatMeta {
        created_at,
        cost_label: chat_cost_label(chat, runs),
    }
}

pub(super) fn ensure(app: &App) {
    let key = HistoryKey {
        chats_sig: crate::app::chat_cache::signature(app),
        filter: app.work.history_filter.clone(),
        today: today_start_secs(),
    };
    if app
        .history_cache
        .try_borrow()
        .is_ok_and(|cache| cache.key.as_ref() == Some(&key))
    {
        return;
    }
    let chats = filter_chats(app);
    let mut run_index: HashMap<&str, &RunSummary> = HashMap::new();
    for run in &app.runs {
        run_index.insert(run.id.as_str(), run);
    }
    let metas: Vec<ChatMeta> = chats
        .iter()
        .map(|chat| chat_meta(chat, &run_index))
        .collect();
    let rows = build_rows_from(&metas, key.today);
    let mut chat_row = vec![0; chats.len()];
    for (row_index, row) in rows.iter().enumerate() {
        if let Row::Chat(chat_index) = row
            && *chat_index < chat_row.len()
        {
            chat_row[*chat_index] = row_index;
        }
    }
    if let Ok(mut cache) = app.history_cache.try_borrow_mut() {
        cache.key = Some(key);
        cache.chats = chats;
        cache.metas = metas;
        cache.rows = rows;
        cache.chat_row = chat_row;
    }
}

pub(crate) fn cached_history_chats(app: &App) -> Vec<Chat> {
    ensure(app);
    app.history_cache.borrow().chats.clone()
}

pub(crate) fn history_chat_count(app: &App) -> usize {
    ensure(app);
    app.history_cache.borrow().chats.len()
}

pub(crate) fn history_chat_at(app: &App, index: usize) -> Option<Chat> {
    ensure(app);
    app.history_cache.borrow().chats.get(index).cloned()
}

pub(super) enum Row {
    Heading(String),
    Chat(usize),
}

pub(super) fn build_rows_from(metas: &[ChatMeta], today_start: i64) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut last_label = String::new();
    for (index, meta) in metas.iter().enumerate() {
        let label = day_label(&meta.created_at, today_start);
        if label != last_label {
            rows.push(Row::Heading(label.clone()));
            last_label = label;
        }
        rows.push(Row::Chat(index));
    }
    rows
}

fn day_label(created_at: &str, today_start: i64) -> String {
    let Some(secs) = parse_rfc3339_secs(created_at) else {
        return "OLDER".to_string();
    };
    let today_index = today_start.div_euclid(86_400);
    let created_index = secs.div_euclid(86_400);
    let diff = today_index - created_index;
    match diff {
        d if d <= 0 => "TODAY".to_string(),
        1 => "YESTERDAY".to_string(),
        2..=7 => "LAST 7 DAYS".to_string(),
        _ => "OLDER".to_string(),
    }
}

pub(super) fn today_start_secs() -> i64 {
    let today = api::today_utc();
    parse_rfc3339_secs(&format!("{today}T00:00:00Z"))
        .or_else(|| parse_rfc3339_secs(&format_rfc3339(now_secs())))
        .unwrap_or(0)
}
