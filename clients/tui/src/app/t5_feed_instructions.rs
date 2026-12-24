use crate::app::{App, Overlay, Screen};
use crate::model::Problem;
use crate::work::feed::{FeedEditorDraft, FeedInstructionsView};

impl App {
    pub fn open_feed_editor(&mut self) {
        if self.overlay != Overlay::None {
            return;
        }
        let Some(view) = self.work.feed_instructions.clone() else {
            if let Some(error) = &self.work.feed_instructions_error {
                self.set_notice(format!("feed instructions unavailable: {error}"));
            } else {
                if let Some(tx) = &self.worker_tx {
                    let _ = tx.send(crate::events::WorkerCommand::RefreshFeedInstructions);
                }
                self.set_notice("feed instructions are loading; press e again");
            }
            return;
        };
        let draft = FeedEditorDraft::from_view(&view);
        let version_selected = 0;
        self.overlay = Overlay::FeedEditor {
            content: draft.content,
            label: draft.label,
            cursor: draft.cursor,
            field: crate::work::FeedEditorField::Content,
            version_selected,
            error: None,
        };
    }

    pub(crate) fn apply_feed_instructions(
        &mut self,
        result: Result<FeedInstructionsView, Problem>,
    ) {
        match result {
            Ok(view) => {
                if let Some(error) = &self.work.feed_instructions_error {
                    self.set_notice(format!("feed instructions loaded after error: {error}"));
                }
                self.work.feed_instructions = Some(view);
                self.work.feed_instructions_error = None;
            }
            Err(problem) => {
                self.work.feed_instructions_error = Some(problem.text());
                if self.screen == Screen::Feed {
                    self.set_notice(format!("feed instructions unavailable: {}", problem.text()));
                }
            }
        }
    }

    pub(crate) fn apply_feed_instructions_saved(
        &mut self,
        result: Result<FeedInstructionsView, Problem>,
    ) {
        match result {
            Ok(view) => {
                let versions = view.versions.len();
                self.work.feed_instructions = Some(view);
                self.work.feed_instructions_error = None;
                if matches!(self.overlay, Overlay::FeedEditor { .. }) {
                    self.overlay = Overlay::None;
                }
                self.set_notice(format!(
                    "feed instructions saved · {versions} version(s) kept"
                ));
            }
            Err(problem) => {
                if let Overlay::FeedEditor { error, .. } = &mut self.overlay {
                    *error = Some(problem.text());
                }
                self.set_notice(format!("feed instructions save failed: {}", problem.text()));
            }
        }
    }

    pub(crate) fn apply_feed_instructions_restored(
        &mut self,
        result: Result<FeedInstructionsView, Problem>,
    ) {
        match result {
            Ok(view) => {
                self.work.feed_instructions = Some(view);
                self.work.feed_instructions_error = None;
                if matches!(self.overlay, Overlay::FeedEditor { .. }) {
                    self.overlay = Overlay::None;
                }
                self.set_notice("feed instructions restored as a new version");
            }
            Err(problem) => {
                if let Overlay::FeedEditor { error, .. } = &mut self.overlay {
                    *error = Some(problem.text());
                }
                self.set_notice(format!("feed restore failed: {}", problem.text()));
            }
        }
    }
}
