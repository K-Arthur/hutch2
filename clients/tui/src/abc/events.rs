//! How the app takes each [`AbcEvent`]: the lists it refreshes, the dialog
//! it closes or marks with the daemon's refusal, and the open conversation
//! it changes. A refusal is shown in the daemon's own words.
use serde_json::Value;

use super::dialog::{Dialog, PickItem, PickPurpose};
use super::model::{Conversation, HandedOff};
use super::state::Connection;
use super::{AbcCommand, AbcEvent, OpenConversation};
use crate::app::{App, Screen};
use crate::model::Problem;

fn said(problem: &Problem) -> String {
    if problem.code.is_empty() {
        problem.message.clone()
    } else {
        format!("{} ({})", problem.message, problem.code)
    }
}

impl App {
    pub fn apply_abc(&mut self, event: AbcEvent) {
        match event {
            AbcEvent::Agents { archived, result } => self.abc_agents(archived, result),
            AbcEvent::Templates(result) => self.abc_templates(result),
            AbcEvent::AgentChanged { what, result } => match result {
                Ok(agent) => {
                    self.work.abc.dialog = None;
                    self.set_notice(format!("{} {what}", agent.label()));
                    self.refresh_agents();
                    self.dispatch_refresh_work();
                }
                Err(problem) => self.abc_refused(&problem),
            },
            AbcEvent::AgentLoaded(result) => self.abc_agent_loaded(result),
            AbcEvent::AgentSaved(result) => self.abc_agent_saved(result),
            AbcEvent::Conversations(result) => {
                self.work.abc.conversations_loading = false;
                match result {
                    Ok(page) => {
                        self.work.abc.conversations = page.items;
                        self.work.abc.conversations_error = None;
                        let count = self.work.abc.visible_conversations().len();
                        self.work.abc.list_selected =
                            self.work.abc.list_selected.min(count.saturating_sub(1));
                    }
                    Err(problem) => self.work.abc.conversations_error = Some(said(&problem)),
                }
            }
            AbcEvent::Created(result) => match result {
                Ok(conversation) => self.open_conversation(&conversation.id, Screen::Conversations),
                Err(problem) => self.abc_refused(&problem),
            },
            AbcEvent::Opened { id, result } => self.abc_opened(&id, result),
            event => self.apply_abc_live(event),
        }
        self.dirty = true;
    }

    fn apply_abc_live(&mut self, event: AbcEvent) {
        match event {
            AbcEvent::Record { id, record } => {
                if let Some(open) = self.open_matching(&id) {
                    open.apply(&record);
                }
            }
            AbcEvent::RunRecord { id, record } => {
                if let Some(open) = self.open_matching(&id) {
                    open.apply_run(&record);
                }
            }
            AbcEvent::Stream { id, lost } => {
                if let Some(open) = self.open_matching(&id) {
                    open.connection = lost.map_or(Connection::Live, Connection::Lost);
                }
            }
            AbcEvent::RunLost {
                id,
                run_id,
                message,
            } => {
                if let Some(open) = self.open_matching(&id) {
                    open.error = Some(format!("tool updates for run {run_id} stopped: {message}"));
                }
            }
            AbcEvent::Posted { id, text, result } => self.abc_posted(&id, &text, result),
            AbcEvent::Cancelled(result) => match result {
                Ok(_) => self.set_notice("stopping the running turns; queued ones are dropped"),
                Err(problem) => self.set_notice(format!("not stopped: {}", said(&problem))),
            },
            AbcEvent::Updated { what, result } => self.abc_updated(what, result),
            AbcEvent::HandedOff(result) => self.abc_handed_off(result),
            event => self.apply_abc_packages(event),
        }
    }

    fn apply_abc_packages(&mut self, event: AbcEvent) {
        match event {
            AbcEvent::Imported(result) => match result {
                Ok(report) => {
                    let count = |key: &str| {
                        report
                            .get(key)
                            .and_then(Value::as_array)
                            .map_or(0, Vec::len)
                    };
                    self.set_notice(format!(
                        "brought in {} chats · {} were already here · {} skipped",
                        count("imported"),
                        count("already_imported"),
                        count("skipped")
                    ));
                    self.refresh_conversations();
                }
                Err(problem) => self.set_notice(format!("nothing brought in: {}", said(&problem))),
            },
            AbcEvent::Packages(result) => match result {
                Ok(packages) => {
                    self.work.abc.package_selected = self
                        .work
                        .abc
                        .package_selected
                        .min(packages.len().saturating_sub(1));
                    self.work.abc.packages = packages;
                    self.work.abc.packages_error = None;
                }
                Err(problem) => self.work.abc.packages_error = Some(said(&problem)),
            },
            AbcEvent::Reviewed(result) => match result {
                Ok((package, review)) => {
                    self.work.abc.dialog = Some(Dialog::Review {
                        review: Box::new(review),
                        package: Box::new(package),
                    });
                }
                Err(problem) => self.abc_refused(&problem),
            },
            AbcEvent::PackageChanged { what, result } => self.abc_package_changed(what, result),
            AbcEvent::Exported(result) => match result {
                Ok((path, digest)) => {
                    self.work.abc.dialog = None;
                    let short: String = digest.chars().take(12).collect();
                    self.set_notice(format!(
                        "signed and saved {} · digest {short}…",
                        path.display()
                    ));
                }
                Err(problem) => self.abc_refused(&problem),
            },
            _ => {}
        }
    }

    fn open_matching(&mut self, id: &str) -> Option<&mut OpenConversation> {
        self.work
            .abc
            .open
            .as_mut()
            .filter(|open| open.conversation.id == id)
    }

    /// Marks the open dialog with the refusal, or shows it as a notice.
    fn abc_refused(&mut self, problem: &Problem) {
        let text = said(problem);
        match self.work.abc.dialog.as_mut() {
            Some(Dialog::Form(form)) => form.error = Some(text),
            Some(Dialog::Pick(pick)) => pick.error = Some(text),
            _ => self.set_notice(format!("refused: {text}")),
        }
    }

    fn abc_agents(&mut self, archived: bool, result: Result<Vec<super::model::AgentRow>, Problem>) {
        match result {
            Ok(agents) if archived => {
                self.work.abc.archived_selected = self
                    .work
                    .abc
                    .archived_selected
                    .min(agents.len().saturating_sub(1));
                self.work.abc.archived_agents = agents;
            }
            Ok(agents) => self.work.abc.agents = agents,
            Err(problem) => self.work.abc.agents_error = Some(said(&problem)),
        }
    }

    fn abc_templates(&mut self, result: Result<Vec<super::model::Template>, Problem>) {
        let Some(Dialog::Pick(pick)) = self.work.abc.dialog.as_mut() else {
            return;
        };
        if pick.purpose != PickPurpose::Template {
            return;
        }
        match result {
            Ok(templates) => {
                pick.items = templates
                    .into_iter()
                    .map(|template| PickItem {
                        id: template.id,
                        label: template.name,
                        detail: format!("{} · {}", template.summary, template.version),
                    })
                    .collect();
                if pick.items.is_empty() {
                    pick.error = Some("the daemon offers no templates".to_string());
                }
            }
            Err(problem) => pick.error = Some(said(&problem)),
        }
    }

    fn abc_opened(
        &mut self,
        id: &str,
        result: Result<(Conversation, Vec<super::model::Message>), Problem>,
    ) {
        if self.work.abc.opening.as_deref() != Some(id) {
            return;
        }
        match result {
            Ok((conversation, messages)) => {
                let mut open = OpenConversation::new(conversation, messages);
                open.handoff = self
                    .work
                    .abc
                    .handoffs
                    .iter()
                    .find(|(job, _)| job == &open.conversation.id)
                    .map(|(_, note)| note.clone());
                self.set_open(open);
            }
            Err(problem) => {
                self.work.abc.opening = None;
                self.set_notice(format!(
                    "could not open the conversation: {}",
                    said(&problem)
                ));
                self.close_conversation();
            }
        }
    }

    fn abc_posted(&mut self, id: &str, text: &str, result: Result<Value, Problem>) {
        let Some(open) = self.open_matching(id) else {
            return;
        };
        open.sending = false;
        match result {
            Ok(_) => {
                if open.draft.trim() == text.trim() {
                    open.draft.clear();
                }
            }
            Err(problem) => open.error = Some(format!("not sent: {}", said(&problem))),
        }
    }

    fn abc_updated(&mut self, what: &str, result: Result<Conversation, Problem>) {
        match result {
            Ok(fresh) => {
                if let Some(open) = self.open_matching(&fresh.id) {
                    // Only the metadata: messages and turns keep coming from the stream.
                    let target = &mut open.conversation;
                    target.title = fresh.title.clone();
                    target.lead_agent_id = fresh.lead_agent_id.clone();
                    target.mention_rule = fresh.mention_rule.clone();
                    target.participants = fresh.participants.clone();
                    target.archived = fresh.archived;
                }
                self.work.abc.dialog = None;
                self.set_notice(format!("{} {what}", fresh.title));
            }
            Err(problem) => self.abc_refused(&problem),
        }
    }

    fn abc_handed_off(&mut self, result: Result<HandedOff, Problem>) {
        match result {
            Ok(mut handed) => {
                let job = handed.conversation.id.clone();
                if let Some(open) = self.work.abc.open.as_mut() {
                    open.marked.clear();
                    open.draft.clear();
                    // The card names where the job came from by its title.
                    if handed.handoff.from_chat == open.conversation.id {
                        handed.handoff.from_chat = open.conversation.title.clone();
                    }
                }
                self.work.abc.handoffs.retain(|(id, _)| id != &job);
                self.work.abc.handoffs.push((job.clone(), handed.handoff));
                self.open_conversation(&job, Screen::Conversations);
            }
            Err(problem) => {
                if let Some(open) = self.work.abc.open.as_mut() {
                    open.error = Some(format!("not handed off: {}", said(&problem)));
                }
            }
        }
    }

    fn abc_package_changed(&mut self, what: &str, result: Result<Value, Problem>) {
        match result {
            Ok(reply) => {
                self.work.abc.dialog = None;
                let status = reply.get("status").and_then(Value::as_str).unwrap_or(what);
                let name = reply
                    .pointer("/package/name")
                    .and_then(Value::as_str)
                    .unwrap_or("the package");
                let text = match status {
                    "update_offered" => format!("a newer {name} is offered; press u to accept it"),
                    other => format!("{name} {other}"),
                };
                self.set_notice(text);
                self.abc_send(AbcCommand::RefreshPackages);
                self.refresh_agents();
                self.dispatch_refresh_work();
            }
            Err(problem) => self.abc_refused(&problem),
        }
    }
}
