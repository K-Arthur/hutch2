//! `/skills` slash command dispatch and compact result notices.

use serde_json::Value;

use crate::events::WorkerCommand;
use crate::model::Problem;

use super::App;

impl App {
    pub fn execute_skills_slash(&mut self, cmd: &str) {
        let mut parts = cmd.split_whitespace();
        let _head = parts.next().unwrap_or("/skills");
        let verb = match parts.next() {
            None | Some("list" | "ls") => "list",
            Some("reload") => "reload",
            Some("enable") => "enable",
            Some("disable") => "disable",
            Some("show" | "inspect") => "inspect",
            Some("use" | "activate") => "use",
            Some("read") => "read",
            Some(other) => {
                self.set_notice(format!("unknown /skills action {other}"));
                return;
            }
        };
        let id = parts.next().map(str::to_string);
        let path = parts.next().map(str::to_string);
        if needs_id(verb) && id.is_none() {
            self.set_notice(format!("usage: /skills {verb} <id>"));
            return;
        }
        if verb == "read" && path.is_none() {
            self.set_notice("usage: /skills read <id> <references/path.md>");
            return;
        }
        let Some(tx) = &self.worker_tx else {
            self.set_notice("daemon not connected");
            return;
        };
        let _ = tx.send(WorkerCommand::SkillsAction {
            verb: verb.to_string(),
            id,
            path,
        });
        self.set_notice(format!("/skills {verb}: asking the daemon"));
    }

    pub fn apply_skills_action(&mut self, verb: &str, result: Result<Value, Problem>) {
        match result {
            Ok(value) => self.set_notice(summarize(verb, &value)),
            Err(problem) => self.set_notice(format!("/skills {verb} failed: {}", problem.text())),
        }
    }
}

fn needs_id(verb: &str) -> bool {
    matches!(verb, "enable" | "disable" | "inspect" | "use" | "read")
}

fn summarize(verb: &str, value: &Value) -> String {
    match verb {
        "list" | "catalog" => summarize_list(value),
        "reload" => format!(
            "skills reloaded: {} total, {} enabled, {} disabled",
            value.get("count").and_then(Value::as_u64).unwrap_or(0),
            value.get("enabled").and_then(Value::as_u64).unwrap_or(0),
            value.get("disabled").and_then(Value::as_u64).unwrap_or(0)
        ),
        "use" | "activate" => format!(
            "skill {} activated ({} bytes of instructions)",
            value.get("id").and_then(Value::as_str).unwrap_or("?"),
            value.get("bytes").and_then(Value::as_u64).unwrap_or(0)
        ),
        "read" => format!(
            "read {} ({} bytes{})",
            value.get("path").and_then(Value::as_str).unwrap_or("?"),
            value.get("bytes").and_then(Value::as_u64).unwrap_or(0),
            if value.get("truncated").and_then(Value::as_bool) == Some(true) {
                ", truncated"
            } else {
                ""
            }
        ),
        "inspect" => format!(
            "{} · digest {} · {} bytes of instructions",
            value.get("name").and_then(Value::as_str).unwrap_or("skill"),
            value
                .get("digest")
                .and_then(Value::as_str)
                .map(|digest| &digest[..digest.len().min(12)])
                .unwrap_or("none"),
            value
                .get("instructions")
                .and_then(Value::as_str)
                .map(str::len)
                .unwrap_or(0)
        ),
        "enable" | "disable" => format!(
            "skill {} {}",
            value.get("skill_id").and_then(Value::as_str).unwrap_or("?"),
            if value.get("enabled").and_then(Value::as_bool) == Some(true) {
                "enabled"
            } else {
                "disabled"
            }
        ),
        _ => value.to_string(),
    }
}

fn summarize_list(value: &Value) -> String {
    let Some(items) = value.as_array() else {
        return value.to_string();
    };
    let ids: Vec<String> = items
        .iter()
        .take(6)
        .map(|item| {
            let id = item.get("id").and_then(Value::as_str).unwrap_or("?");
            if item.get("enabled").and_then(Value::as_bool) == Some(false) {
                format!("{id}(off)")
            } else {
                id.to_string()
            }
        })
        .collect();
    let more = if items.len() > 6 { " …" } else { "" };
    format!("{} skills: {}{more}", items.len(), ids.join(", "))
}
