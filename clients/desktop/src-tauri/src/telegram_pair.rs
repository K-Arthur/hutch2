//! Finds the Telegram account to pair with: after the person says hello to
//! their new bot, the bot's latest message tells Hutch who they are, so
//! nobody has to look up a numeric user ID. The read is acknowledged so the
//! channel worker never treats that hello as a task.

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

const TELEGRAM_API: &str = "https://api.telegram.org";

/// The sender and authorized private chat of the newest private message to
/// the bot, plus the update id to acknowledge. `None` when nobody has written.
pub fn latest_sender(updates: &Value) -> Option<(Value, i64)> {
    let items = updates.get("result")?.as_array()?;
    items.iter().rev().find_map(|item| {
        let update_id = item.get("update_id")?.as_i64()?;
        let message = item.get("message")?;
        let chat = message.get("chat")?;
        if chat.get("type")?.as_str()? != "private" {
            return None;
        }
        let chat_id = chat.get("id")?.as_i64()?;
        let from = message.get("from")?;
        let id = from.get("id")?.as_i64()?;
        let name = from
            .get("username")
            .and_then(Value::as_str)
            .map(|name| format!("@{name}"))
            .or_else(|| {
                from.get("first_name")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default();
        Some((
            json!({
                "user_id": id.to_string(),
                "chat_id": chat_id.to_string(),
                "name": name
            }),
            update_id,
        ))
    })
}

pub fn valid_token(token: &str) -> bool {
    let Some((bot, secret)) = token.split_once(':') else {
        return false;
    };
    !bot.is_empty()
        && bot.chars().all(|c| c.is_ascii_digit())
        && secret.len() >= 20
        && secret
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn find_sender(token: &str) -> Result<Value, String> {
    let token = token.trim();
    if !valid_token(token) {
        return Err("That doesn't look like the code BotFather sends. It has a number, a colon, then letters.".to_string());
    }
    let updates = get(&format!("{TELEGRAM_API}/bot{token}/getUpdates?timeout=0"))?;
    if updates.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err("Telegram didn't accept that code. Copy it again from BotFather.".to_string());
    }
    let (sender, update_id) = latest_sender(&updates).ok_or(
        "Your bot hasn't had a message yet. Open it in Telegram, send hello, then try again.",
    )?;
    get(&format!(
        "{TELEGRAM_API}/bot{token}/getUpdates?timeout=0&offset={}",
        update_id + 1
    ))?;
    Ok(sender)
}

/// The bot code is part of the address, so the address goes to curl on its
/// standard input rather than on the command line, where other programs on
/// the computer could read it.
fn get(url: &str) -> Result<Value, String> {
    let mut child = Command::new("curl")
        .args(["-sS", "--max-time", "15", "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("curl is not available: {error}"))?;
    child
        .stdin
        .take()
        .ok_or("curl's input is unavailable")?
        .write_all(format!("url = \"{url}\"\n").as_bytes())
        .map_err(|error| format!("cannot reach Telegram: {error}"))?;
    let output = child
        .wait_with_output()
        .map_err(|error| format!("cannot reach Telegram: {error}"))?;
    if !output.status.success() {
        return Err(
            "Hutch couldn't reach Telegram. Check the internet connection and try again."
                .to_string(),
        );
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|_| "Telegram sent back something Hutch couldn't read.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_private_sender_is_the_one_to_pair() {
        let updates = json!({ "ok": true, "result": [
            { "update_id": 10, "message": { "chat": { "type": "private" }, "from": { "id": 111, "first_name": "Old" } } },
            { "update_id": 11, "message": { "chat": { "type": "private", "id": 9001 }, "from": { "id": 222, "first_name": "Sam", "username": "sam_k" } } },
            { "update_id": 12, "message": { "chat": { "type": "group" }, "from": { "id": 333 } } },
            { "update_id": 13, "edited_message": { "chat": { "type": "private" }, "from": { "id": 444 } } }
        ]});
        let (sender, update_id) = latest_sender(&updates).expect("a sender");
        assert_eq!(sender["user_id"], "222");
        assert_eq!(sender["chat_id"], "9001");
        assert_eq!(sender["name"], "@sam_k");
        assert_eq!(update_id, 11);
        assert!(latest_sender(&json!({ "ok": true, "result": [] })).is_none());
    }

    #[test]
    fn only_a_botfather_code_is_sent_anywhere() {
        assert!(valid_token("7712340981:AAH8b2kQ9xYzZ1_abcdefghij-Qk"));
        assert!(!valid_token("not a token"));
        assert!(!valid_token("7712340981:short"));
        assert!(!valid_token("77x:AAH8b2kQ9xYzZ1_abcdefghijQk"));
        assert!(!valid_token("7712340981:AAH8b2kQ9xYzZ1\"abcdefghijQk"));
    }
}
