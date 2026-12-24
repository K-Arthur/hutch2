use crate::app::{App, Screen};
use crate::events::WorkerCommand;
use crate::model::Problem;
use crate::work::chats::ChatKind;
use crate::work::export::ExportedFile;

struct ExportTarget {
    chat_id: String,
    title: String,
    kind: String,
    run_ids: Vec<String>,
    allow_live_private: bool,
}

fn export_target(app: &App) -> Result<ExportTarget, String> {
    if app.screen == Screen::PrivateChat {
        let Some(run_id) = app.private.active_run().map(|run| run.id.clone()) else {
            return Err("Private chats are not saved; nothing to export".to_string());
        };
        return Ok(ExportTarget {
            chat_id: "private".to_string(),
            title: "Private chat".to_string(),
            kind: "chat".to_string(),
            run_ids: vec![run_id],
            allow_live_private: true,
        });
    }
    let Some(chat) = app.current_chat() else {
        return Err("no chat to export".to_string());
    };
    if chat.is_private() {
        return Err("Private chats are not saved; nothing to export".to_string());
    }
    if chat.run_ids.is_empty() {
        return Err("this chat has no saved runs to export yet".to_string());
    }
    let kind = match chat.kind {
        ChatKind::Main => "main",
        ChatKind::Job => "job",
        ChatKind::Private => "chat",
    };
    Ok(ExportTarget {
        chat_id: chat.id,
        title: chat.title,
        kind: kind.to_string(),
        run_ids: chat.run_ids,
        allow_live_private: false,
    })
}

impl App {
    pub fn dispatch_export_session(&mut self, format: &str, destination: Option<&str>) {
        let format = match format {
            "md" | "markdown" => "markdown",
            "json" => "json",
            _ => {
                self.set_notice("usage: /export md|json [path]");
                return;
            }
        };
        let target = match export_target(self) {
            Ok(target) => target,
            Err(message) => {
                self.set_notice(message);
                return;
            }
        };
        let Some(tx) = self.worker_tx.clone() else {
            self.set_notice("Channel is not connected");
            return;
        };
        let _ = tx.send(WorkerCommand::ExportSession {
            chat_id: target.chat_id,
            title: target.title,
            kind: target.kind,
            run_ids: target.run_ids,
            format: format.to_string(),
            allow_live_private: target.allow_live_private,
            destination: destination.map(str::to_string),
            app_data: self.app_data.clone(),
        });
        self.set_notice(format!("exporting this chat as {format}…"));
        self.dirty = true;
    }

    pub fn execute_slash_export(&mut self, input: &str) {
        match crate::work::export::parse_export_command(input) {
            Ok((format, destination)) => {
                self.dispatch_export_session(&format, destination.as_deref());
            }
            Err(message) => self.set_notice(message),
        }
    }

    pub fn apply_exported(&mut self, format: &str, result: Result<ExportedFile, Problem>) {
        match result {
            Ok(file) => self.set_notice(format!(
                "exported {format} ({} records, {} bytes) to {}",
                file.record_count, file.bytes, file.path
            )),
            Err(problem) => self.set_notice(format!("export failed: {}", problem.text())),
        }
    }
}
