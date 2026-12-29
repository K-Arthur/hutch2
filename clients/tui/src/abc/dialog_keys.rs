//! Keys inside an open dialog, and what confirming each one sends.
use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent};
use serde_json::{Value, json};

use super::dialog::{ConfirmAction, Dialog, Form, FormPurpose, Pick, PickPurpose};
use super::keys::{group_body, step};
use super::{AbcCommand, new_key};
use crate::app::App;

/// `~/` at the start of a typed path means the home folder.
pub fn expand_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(path),
    }
}

impl App {
    /// Handles the key when a dialog is open; false when none is.
    pub fn abc_dialog_key(&mut self, key: KeyEvent) -> bool {
        let Some(dialog) = self.work.abc.dialog.take() else {
            return false;
        };
        let kept = match dialog {
            Dialog::Form(form) => self.form_key(form, key),
            Dialog::Pick(pick) => self.pick_key(pick, key),
            Dialog::Confirm { text, action } => match key.code {
                KeyCode::Char('y') => {
                    self.confirm(action);
                    None
                }
                KeyCode::Char('n') | KeyCode::Esc => None,
                _ => Some(Dialog::Confirm { text, action }),
            },
            Dialog::Review { review, package } => match key.code {
                KeyCode::Char('y') if review.acceptable() => {
                    let digest = review.digest.clone();
                    self.abc_send(AbcCommand::Install {
                        package: *package.clone(),
                        digest,
                        key: new_key("install"),
                    });
                    Some(Dialog::Review { review, package })
                }
                KeyCode::Esc | KeyCode::Char('n') => None,
                _ => Some(Dialog::Review { review, package }),
            },
        };
        // An answer may already have replaced the dialog; keep that one.
        if self.work.abc.dialog.is_none() {
            self.work.abc.dialog = kept;
        }
        self.dirty = true;
        true
    }

    fn form_key(&mut self, mut form: Form, key: KeyEvent) -> Option<Dialog> {
        match key.code {
            KeyCode::Esc => return None,
            KeyCode::Tab | KeyCode::Down => form.next_field(1),
            KeyCode::BackTab | KeyCode::Up => form.next_field(-1),
            KeyCode::Backspace => form.backspace(),
            KeyCode::Char(ch) => form.type_char(ch),
            KeyCode::Enter => match self.submit_form(&form) {
                Ok(()) => form.error = Some("sent · waiting for the daemon".to_string()),
                Err(message) => form.error = Some(message),
            },
            _ => {}
        }
        Some(Dialog::Form(form))
    }

    fn submit_form(&mut self, form: &Form) -> Result<(), String> {
        let need = |index: usize, what: &str| {
            let value = form.value(index);
            if value.is_empty() {
                Err(format!("{what} is needed"))
            } else {
                Ok(value.to_string())
            }
        };
        let command = match &form.purpose {
            FormPurpose::Clone { source } => {
                let mut body = json!({ "id": need(0, "the new id")? });
                if !form.value(1).is_empty() {
                    body["name"] = json!(form.value(1));
                }
                if !form.value(2).is_empty() {
                    body["workspace"] = json!(expand_home(form.value(2)).display().to_string());
                }
                AbcCommand::CloneAgent {
                    source: source.clone(),
                    body,
                    key: new_key("clone"),
                }
            }
            FormPurpose::Rename { id } => AbcCommand::Patch {
                id: id.clone(),
                patch: json!({ "title": need(0, "a title")? }),
                key: new_key("conv"),
            },
            FormPurpose::InstallPath => AbcCommand::ReviewFile {
                path: expand_home(&need(0, "a file")?),
            },
            FormPurpose::Export { agent_ids } => {
                let body = export_body(
                    agent_ids,
                    &need(0, "a package id")?,
                    &need(1, "a name")?,
                    &need(2, "a version")?,
                );
                AbcCommand::Export {
                    body,
                    path: expand_home(&need(3, "where to save")?),
                    key: new_key("export"),
                }
            }
        };
        self.abc_send(command);
        Ok(())
    }

    fn pick_key(&mut self, mut pick: Pick, key: KeyEvent) -> Option<Dialog> {
        if pick.typing {
            match key.code {
                KeyCode::Tab | KeyCode::Esc | KeyCode::Enter => pick.typing = false,
                KeyCode::Backspace => {
                    pick.group_title.pop();
                }
                KeyCode::Char(ch) => pick.group_title.push(ch),
                _ => {}
            }
            return Some(Dialog::Pick(pick));
        }
        match key.code {
            KeyCode::Esc => return None,
            KeyCode::Down | KeyCode::Char('j') => {
                pick.selected = step(pick.selected, pick.items.len(), 1)
            }
            KeyCode::Up | KeyCode::Char('k') => {
                pick.selected = step(pick.selected, pick.items.len(), -1)
            }
            KeyCode::Char(' ') if pick.many() => pick.toggle(),
            KeyCode::Char('m') if pick.purpose == PickPurpose::Group => {
                pick.mentions_only = !pick.mentions_only
            }
            KeyCode::Tab if pick.purpose == PickPurpose::Group => pick.typing = true,
            KeyCode::Enter => match self.submit_pick(&pick) {
                Ok(Some(next)) => return Some(next),
                Ok(None) => pick.error = Some("sent · waiting for the daemon".to_string()),
                Err(message) => pick.error = Some(message),
            },
            _ => {}
        }
        Some(Dialog::Pick(pick))
    }

    /// Sends the pick's command, or returns the next dialog.
    fn submit_pick(&mut self, pick: &Pick) -> Result<Option<Dialog>, String> {
        let current = pick.current().map(|item| item.id.clone());
        match pick.purpose {
            PickPurpose::Direct => {
                let agent_id = current.ok_or("there is no agent to choose")?;
                let body = json!({ "kind": "dm", "agent_id": agent_id });
                self.abc_send(AbcCommand::CreateConversation {
                    body,
                    key: new_key("conv"),
                });
            }
            PickPurpose::Group => {
                let body = group_body(pick)?;
                self.abc_send(AbcCommand::CreateConversation {
                    body,
                    key: new_key("conv"),
                });
            }
            PickPurpose::Template => {
                let template_id = current.ok_or("there is no template to choose")?;
                let body = json!({ "template_id": template_id });
                self.abc_send(AbcCommand::CreateAgent {
                    body,
                    key: new_key("agent"),
                });
            }
            PickPurpose::ExportAgents => {
                if pick.chosen.is_empty() {
                    return Err("choose one to eight agents with space".to_string());
                }
                return Ok(Some(Dialog::Form(export_form(&pick.chosen))));
            }
        }
        Ok(None)
    }

    fn confirm(&mut self, action: ConfirmAction) {
        let command = match action {
            ConfirmAction::ArchiveAgent { id } => AbcCommand::SetAgentState {
                id,
                state: "archived".into(),
                key: new_key("agent"),
            },
            ConfirmAction::ArchiveConversation { id } => AbcCommand::Patch {
                id,
                patch: json!({ "archived": true }),
                key: new_key("conv"),
            },
            ConfirmAction::RemovePackage { id } => AbcCommand::RemovePackage {
                id,
                key: new_key("package"),
            },
            ConfirmAction::AcceptUpdate { id } => AbcCommand::AcceptUpdate {
                id,
                key: new_key("package"),
            },
            ConfirmAction::Import { chats } => AbcCommand::Import {
                chats,
                key: new_key("import"),
            },
        };
        self.abc_send(command);
    }
}

fn export_form(agent_ids: &[String]) -> Form {
    let first = agent_ids.first().map_or("agents", String::as_str);
    let version = crate::versions::FIRST_PACKAGE_VERSION;
    let path = format!("~/{first}-{version}.hutchbot");
    Form::new(
        FormPurpose::Export {
            agent_ids: agent_ids.to_vec(),
        },
        "Export as a bot package",
        &[
            ("PACKAGE ID", first),
            ("NAME", first),
            ("VERSION", version),
            ("SAVE TO", path.as_str()),
        ],
    )
}

/// One agent opens a direct chat; more open a group led by the first chosen.
fn export_body(agent_ids: &[String], id: &str, name: &str, version: &str) -> Value {
    let lead = agent_ids.first().cloned().unwrap_or_default();
    let mut entry = json!({ "kind": "dm", "title": name, "lead": lead });
    if agent_ids.len() > 1 {
        entry = json!({ "kind": "group", "title": name, "lead": lead, "members": agent_ids[1..], "mention_rule": "lead" });
    }
    json!({ "id": id, "name": name, "version": version, "agent_ids": agent_ids, "entry": entry })
}
