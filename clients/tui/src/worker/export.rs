use std::sync::mpsc::Sender;

use crate::api_work;
use crate::channel::DaemonClient;
use crate::events::{AppEvent, WorkerCommand};
use crate::model::Problem;
use crate::work::export::{ExportSessionRequest, save_response};

pub(super) fn handle(client: &DaemonClient, tx: &Sender<AppEvent>, command: WorkerCommand) {
    let WorkerCommand::ExportSession {
        chat_id,
        title,
        kind,
        run_ids,
        format,
        allow_live_private,
        destination,
        app_data,
    } = command
    else {
        return;
    };
    let request = ExportSessionRequest {
        chat_id: &chat_id,
        title: &title,
        kind: &kind,
        run_ids: &run_ids,
        format: &format,
        allow_live_private,
    };
    let result = api_work::export_session(client, &request).and_then(|response| {
        let env_dir = std::env::var(crate::work::export::EXPORT_DIR_ENV).ok();
        save_response(
            &app_data,
            env_dir.as_deref(),
            destination.as_deref(),
            &format,
            &title,
            &response,
        )
        .map_err(|message| Problem::new(500, "export_write_failed", message))
    });
    let _ = tx.send(AppEvent::Exported { format, result });
}
