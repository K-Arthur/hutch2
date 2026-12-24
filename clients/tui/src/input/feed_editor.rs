use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::{App, Overlay};
use crate::events::WorkerCommand;
use crate::work::feed::FeedEditorDraft;
use crate::work::state::FeedEditorField;

/// Shown in the editor's status line instead of acting, until the same key is
/// pressed again. Any other key withdraws it.
const DISCARD_PROMPT: &str = "You have unsaved edits · Esc again to discard them · ctrl+s saves";
const RESTORE_PROMPT: &str =
    "Restoring will replace your unsaved edits · press r again to restore, or ctrl+s to save first";

pub(super) fn next_feed_editor_field(field: FeedEditorField, forward: bool) -> FeedEditorField {
    match (field, forward) {
        (FeedEditorField::Content, true) => FeedEditorField::Label,
        (FeedEditorField::Label, true) => FeedEditorField::Versions,
        (FeedEditorField::Versions, true) => FeedEditorField::Content,
        (FeedEditorField::Content, false) => FeedEditorField::Versions,
        (FeedEditorField::Label, false) => FeedEditorField::Content,
        (FeedEditorField::Versions, false) => FeedEditorField::Label,
    }
}

impl App {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn feed_editor_overlay_key(
        &mut self,
        key: KeyEvent,
        content: String,
        label: String,
        cursor: usize,
        field: FeedEditorField,
        version_selected: usize,
        error: Option<String>,
    ) {
        let draft = FeedEditorDraft {
            content,
            label,
            cursor,
        };
        let next = self.apply_feed_editor_key(key, draft, field, version_selected, error);
        if let Some(overlay) = next {
            self.overlay = overlay;
        }
    }

    fn apply_feed_editor_key(
        &mut self,
        key: KeyEvent,
        mut draft: FeedEditorDraft,
        mut field: FeedEditorField,
        mut version_selected: usize,
        previous_error: Option<String>,
    ) -> Option<Overlay> {
        let dirty = self.feed_editor_dirty(&draft);
        if key.code == KeyCode::Esc {
            if dirty && previous_error.as_deref() != Some(DISCARD_PROMPT) {
                return Some(Overlay::FeedEditor {
                    content: draft.content,
                    label: draft.label,
                    cursor: draft.cursor,
                    field,
                    version_selected,
                    error: Some(DISCARD_PROMPT.to_string()),
                });
            }
            self.overlay = Overlay::None;
            self.set_notice("feed editor closed; nothing was saved");
            return None;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('s' | 'S'))
        {
            self.save_feed_editor(&draft);
            return Some(Overlay::FeedEditor {
                content: draft.content,
                label: draft.label,
                cursor: draft.cursor,
                field,
                version_selected,
                error: Some("saving...".to_string()),
            });
        }
        let mut error = None;
        let ask_before_restoring = dirty && previous_error.as_deref() != Some(RESTORE_PROMPT);
        if self.feed_editor_field_key(
            key,
            &mut draft,
            &mut field,
            &mut version_selected,
            &mut error,
            ask_before_restoring,
        ) {
            return None;
        }
        Some(Overlay::FeedEditor {
            content: draft.content,
            label: draft.label,
            cursor: draft.cursor,
            field,
            version_selected,
            error,
        })
    }

    /// Returns true when the restore was dispatched and the overlay should stay as-is.
    fn feed_editor_field_key(
        &mut self,
        key: KeyEvent,
        draft: &mut FeedEditorDraft,
        field: &mut FeedEditorField,
        version_selected: &mut usize,
        error: &mut Option<String>,
        ask_before_restoring: bool,
    ) -> bool {
        match key.code {
            KeyCode::Tab => *field = next_feed_editor_field(*field, true),
            KeyCode::BackTab => *field = next_feed_editor_field(*field, false),
            _ => match *field {
                FeedEditorField::Content => self.edit_feed_content(key, draft),
                FeedEditorField::Label => {
                    let clean = !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
                    if clean {
                        self.edit_feed_label(key, draft);
                    }
                }
                FeedEditorField::Versions => {
                    return self.edit_feed_versions(
                        key,
                        version_selected,
                        error,
                        ask_before_restoring,
                    );
                }
            },
        }
        false
    }

    fn edit_feed_content(&mut self, key: KeyEvent, draft: &mut FeedEditorDraft) {
        match key.code {
            KeyCode::Enter => draft.insert_char('\n'),
            KeyCode::Left => draft.move_left(),
            KeyCode::Right => draft.move_right(),
            KeyCode::Up => draft.move_line(-1),
            KeyCode::Down => draft.move_line(1),
            KeyCode::Home => draft.line_start(),
            KeyCode::End => draft.line_end(),
            KeyCode::Backspace => draft.backspace(),
            KeyCode::Delete => draft.delete(),
            KeyCode::Char(ch)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                    && !ch.is_control() =>
            {
                draft.insert_char(ch);
            }
            _ => {}
        }
    }

    fn edit_feed_label(&mut self, key: KeyEvent, draft: &mut FeedEditorDraft) {
        match key.code {
            KeyCode::Enter => self.save_feed_editor(draft),
            KeyCode::Backspace => {
                draft.label.pop();
            }
            KeyCode::Char(ch) if !ch.is_control() => draft.label.push(ch),
            _ => {}
        }
    }

    /// Returns true when the overlay closed (restore dispatched).
    fn edit_feed_versions(
        &mut self,
        key: KeyEvent,
        selected: &mut usize,
        error: &mut Option<String>,
        ask_before_restoring: bool,
    ) -> bool {
        let versions = self
            .work
            .feed_instructions
            .as_ref()
            .map(|view| view.versions.len().saturating_sub(1))
            .unwrap_or(0);
        match key.code {
            KeyCode::Char('j') | KeyCode::Down if versions > 0 => {
                *selected = (*selected + 1).min(versions - 1);
            }
            KeyCode::Char('k') | KeyCode::Up => *selected = selected.saturating_sub(1),
            KeyCode::Char('r' | 'R') | KeyCode::Enter => {
                if ask_before_restoring {
                    *error = Some(RESTORE_PROMPT.to_string());
                    return false;
                }
                let Some(view) = self.work.feed_instructions.as_ref() else {
                    *error = Some("feed instructions are not loaded".to_string());
                    return false;
                };
                let Some(version) = view.versions.get(*selected + 1) else {
                    *error = Some("no earlier version saved yet".to_string());
                    return false;
                };
                let version_id = version.id.clone();
                if let Some(tx) = &self.worker_tx {
                    let _ = tx.send(WorkerCommand::RestoreFeedInstructions { version_id });
                    self.set_notice("restoring feed instruction version");
                    return true;
                }
                *error = Some("Channel is not connected".to_string());
                return false;
            }
            _ => {}
        }
        false
    }

    /// True when the text differs from what the daemon last saved. A version
    /// label on its own is not work worth guarding.
    fn feed_editor_dirty(&self, draft: &FeedEditorDraft) -> bool {
        let saved = self
            .work
            .feed_instructions
            .as_ref()
            .map_or("", |view| view.content.as_str());
        draft.content != saved
    }

    fn save_feed_editor(&mut self, draft: &FeedEditorDraft) {
        let Some(tx) = &self.worker_tx else {
            self.set_notice("Channel is not connected");
            return;
        };
        let label = draft.label.trim();
        let _ = tx.send(WorkerCommand::SaveFeedInstructions {
            content: draft.content.clone(),
            label: (!label.is_empty()).then(|| label.to_string()),
        });
        self.set_notice("saving feed instructions");
    }

    pub(super) fn paste_feed_editor(&mut self, text: &str) -> bool {
        let Overlay::FeedEditor {
            content,
            label,
            cursor,
            field,
            ..
        } = &mut self.overlay
        else {
            return false;
        };
        match field {
            FeedEditorField::Content => {
                let mut draft = FeedEditorDraft {
                    content: std::mem::take(content),
                    label: String::new(),
                    cursor: *cursor,
                };
                let clean: String = text.chars().filter(|ch| *ch != '\r').collect();
                draft.insert_str(&clean);
                *content = draft.content;
                *cursor = draft.cursor;
            }
            FeedEditorField::Label => {
                for ch in text.chars().filter(|ch| !ch.is_control()) {
                    label.push(ch);
                }
            }
            FeedEditorField::Versions => return true,
        }
        true
    }
}
