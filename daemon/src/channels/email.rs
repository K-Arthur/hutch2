use std::path::PathBuf;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::channel::ChannelState;
use crate::json::Json;

use super::config::EmailSettings;
use super::identity;
use super::jobs::{self, Incoming};
use super::mail;
use super::records::{self, ChannelTarget};
use super::state;

const MAX_PROCESSED: usize = 1000;

pub struct EmailWorker {
    state: Arc<ChannelState>,
    app_data: PathBuf,
    settings: EmailSettings,
    password: String,
    smtp_password: Option<String>,
    processed: Vec<String>,
}

pub fn spawn(
    state: Arc<ChannelState>,
    app_data: PathBuf,
    settings: EmailSettings,
    password: String,
    smtp_password: Option<String>,
) -> JoinHandle<()> {
    let processed = state::load_json(&app_data, "email")
        .get("processed")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Json::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let mut worker = EmailWorker {
        state,
        app_data,
        settings,
        password,
        smtp_password,
        processed,
    };
    thread::spawn(move || worker.run())
}

impl EmailWorker {
    fn run(&mut self) {
        while !self.stopped() {
            if let Err(error) = self.poll_once() {
                eprintln!("hutch email channel: {error}");
                self.pause(Duration::from_millis(500));
            }
            let state = Arc::clone(&self.state);
            let mut send = |target: &ChannelTarget, text: &str| self.send_reply(target, text);
            if let Err(error) = jobs::poll_notifications_with(&state, "email", true, &mut send) {
                eprintln!("hutch email channel: {error}");
            }
            self.pause(Duration::from_millis(self.settings.poll_interval_ms));
        }
    }

    fn stopped(&self) -> bool {
        self.state.stop.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn pause(&self, duration: Duration) {
        let step = Duration::from_millis(100);
        let mut waited = Duration::ZERO;
        while waited < duration && !self.stopped() {
            thread::sleep(step.min(duration - waited));
            waited += step;
        }
    }

    fn poll_once(&mut self) -> Result<(), String> {
        let uids = mail::search_unseen(&self.settings, &self.password)?;
        for uid in uids {
            if self.stopped() {
                break;
            }
            let key = format!("{}:{uid}", self.settings.folder);
            if self.processed.contains(&key) {
                continue;
            }
            self.process_uid(uid)?;
            self.mark_processed(key)?;
        }
        Ok(())
    }

    fn process_uid(&self, uid: u32) -> Result<(), String> {
        let store = jobs::store_of(&self.state)?;
        let header = mail::fetch_header(&self.settings, &self.password, uid)?;
        let sender = mail::sender_address(&header.from);
        let message_id = mail::message_id_for(uid, &header);
        if !identity::email_paired(&self.settings.paired_address, &sender) {
            return records::record_unpaired(
                &store,
                "email",
                &sender,
                &message_id,
                "sender is not the paired email address",
            );
        }
        if !identity::subject_allowed(self.settings.subject_marker.as_deref(), &header.subject) {
            return refuse_metadata(&store, &sender, &message_id, "subject marker did not match");
        }
        self.notify_arrival(&sender, &header.subject, &message_id);
        let body = mail::fetch_body(&self.settings, &self.password, uid)?;
        let message = body.trim().to_string();
        if message.is_empty() {
            return refuse_metadata(
                &store,
                &sender,
                &message_id,
                "email has no readable text body",
            );
        }
        let target = ChannelTarget {
            chat_id: sender.clone(),
            message_id: message_id.clone(),
            subject: Some(header.subject.clone()),
            references: mail::reply_references(&header),
        };
        let thread = mail::thread_key(&header);
        let conversation_key = format!(
            "email:{}:{}",
            self.settings.paired_address.trim().to_ascii_lowercase(),
            thread
        );
        let replies = jobs::handle_incoming(
            &self.state,
            Incoming {
                channel: "email".to_string(),
                sender,
                conversation_key,
                message_id,
                message,
                target: target.clone(),
            },
        );
        for reply in replies {
            self.send_reply(&target, &reply)?;
        }
        Ok(())
    }

    fn notify_arrival(&self, sender: &str, subject: &str, message_id: &str) {
        if let Err(error) = crate::scheduler::email_arrived(
            &self.state,
            sender,
            subject,
            message_id,
            &crate::time::now_rfc3339(),
        ) {
            eprintln!("hutch email channel: trigger dispatch failed: {error}");
        }
    }

    fn mark_processed(&mut self, key: String) -> Result<(), String> {
        self.processed.push(key);
        if self.processed.len() > MAX_PROCESSED {
            let drop_count = self.processed.len() - MAX_PROCESSED;
            self.processed.drain(0..drop_count);
        }
        let value = Json::object(vec![(
            "processed",
            Json::Array(
                self.processed
                    .iter()
                    .map(|item| Json::string(item.as_str()))
                    .collect(),
            ),
        )]);
        state::save_json(&self.app_data, "email", &value)
    }

    fn send_reply(&self, target: &ChannelTarget, text: &str) -> Result<(), String> {
        if self.settings.smtp_host.is_none() || self.settings.from_address.is_none() {
            eprintln!("hutch email channel: outbound email is not configured; reply not sent");
            return Ok(());
        }
        let smtp_password = self.smtp_password.as_deref().unwrap_or(&self.password);
        let mut references = target.references.clone();
        if !target.message_id.is_empty() && !references.contains(&target.message_id) {
            references.push(target.message_id.clone());
        }
        let in_reply_to = (!target.message_id.is_empty()).then_some(target.message_id.as_str());
        let outgoing = mail::OutgoingMail {
            to: &target.chat_id,
            subject: target.subject.as_deref().unwrap_or(""),
            body: text,
            in_reply_to,
            references: &references,
        };
        mail::send_mail(&self.app_data, &self.settings, smtp_password, &outgoing)
    }
}

fn refuse_metadata(
    store: &crate::store::Store,
    sender: &str,
    message_id: &str,
    detail: &str,
) -> Result<(), String> {
    records::record_refusal(
        store,
        None,
        "email",
        "channel message refused",
        Json::object(vec![
            ("channel", Json::string("email")),
            ("sender", Json::string(sender)),
            ("message_id", Json::string(message_id)),
            ("detail", Json::string(detail)),
        ]),
    )
}
