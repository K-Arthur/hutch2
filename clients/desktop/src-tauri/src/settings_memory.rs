use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde_json::{Value, json};

struct BotEntry {
    id: String,
    name: String,
    configured: bool,
    shared_with: Vec<String>,
}

pub fn view(app_data: &Path) -> Result<Value, String> {
    let mut bots = load_bots(app_data)?;
    if !bots.iter().any(|bot| bot.id == "default") {
        bots.push(BotEntry {
            id: "default".to_string(),
            name: "Hutch".to_string(),
            configured: false,
            shared_with: Vec::new(),
        });
    }
    bots.sort_by(|left, right| left.id.cmp(&right.id));
    let known: BTreeSet<String> = bots.iter().map(|bot| bot.id.clone()).collect();
    let entries: Vec<Value> = bots
        .iter()
        .map(|bot| bot_json(app_data, bot, &known))
        .collect();
    Ok(json!({
        "available": true,
        "about_you": file_json(app_data, "memory/about-you.md"),
        "bots": entries,
        "private_chat": {
            "rule": "Private chats keep cost only, no content.",
            "availability": "The private chat surface is open from the Private switch on New chat. Its content is live only; closing it or reloading leaves only the cost record, with no content.",
        },
        "memory_root": app_data.join("memory").to_string_lossy(),
    }))
}

fn load_bots(app_data: &Path) -> Result<Vec<BotEntry>, String> {
    let directory = app_data.join("bots");
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot read {}: {error}", directory.display())),
    };
    let mut paths: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|value| value.to_str()) == Some("json"))
        .collect();
    paths.sort();
    let mut bots = Vec::new();
    for path in paths {
        bots.push(read_bot(&path)?);
    }
    Ok(bots)
}

fn read_bot(path: &Path) -> Result<BotEntry, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))?;
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_string();
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or(&stem)
        .to_string();
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(&id)
        .to_string();
    let shared_with = parse_grants(&value, path)?;
    Ok(BotEntry {
        id,
        name,
        configured: true,
        shared_with,
    })
}

fn parse_grants(value: &Value, path: &Path) -> Result<Vec<String>, String> {
    let Some(memory) = value.get("memory") else {
        return Ok(Vec::new());
    };
    let Some(items) = memory.get("shared_with").and_then(Value::as_array) else {
        return Err(format!(
            "{}: memory.shared_with must be an array",
            path.display()
        ));
    };
    items
        .iter()
        .map(|item| {
            item.as_str().map(str::to_string).ok_or_else(|| {
                format!(
                    "{}: memory.shared_with entries must be strings",
                    path.display()
                )
            })
        })
        .collect()
}

fn bot_json(app_data: &Path, bot: &BotEntry, known: &BTreeSet<String>) -> Value {
    let relative = format!("memory/bots/{}.md", bot.id);
    let mut readers = vec![bot.id.clone()];
    for granted in &bot.shared_with {
        if known.contains(granted) && !readers.contains(granted) {
            readers.push(granted.clone());
        }
    }
    let mut file = file_json(app_data, &relative);
    if let Some(map) = file.as_object_mut() {
        map.insert("bot_id".to_string(), json!(bot.id));
        map.insert("bot_name".to_string(), json!(bot.name));
        map.insert("configured".to_string(), json!(bot.configured));
        map.insert("shared_with".to_string(), json!(bot.shared_with));
        map.insert("readers".to_string(), json!(readers));
    }
    file
}

fn file_json(app_data: &Path, relative: &str) -> Value {
    let path = app_data.join(relative);
    let metadata = fs::metadata(&path).ok();
    json!({
        "relative": relative,
        "path": path.to_string_lossy(),
        "exists": metadata.is_some(),
        "bytes": metadata.map(|item| item.len()).unwrap_or(0),
    })
}
