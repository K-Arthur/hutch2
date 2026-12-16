use serde_json::Value;

use crate::app::App;
use crate::model::Problem;

impl App {
    pub(crate) fn apply_brief(&mut self, result: Result<Value, Problem>) {
        match result {
            Ok(value) => match crate::work::feed::parse_brief(&value) {
                Ok(brief) => {
                    self.work.brief = Some(brief);
                    self.work.brief_error = None;
                    self.work.brief_not_ready = None;
                    self.refresh_feed_local();
                }
                Err(error) => {
                    self.work.brief = None;
                    self.work.brief_error = Some(format!("invalid brief: {error}"));
                }
            },
            Err(problem) if problem.code == "brief_not_ready" => {
                self.work.brief = None;
                self.work.brief_not_ready = Some(problem.message);
                self.work.brief_error = None;
            }
            Err(problem) => self.work.brief_error = Some(problem.text()),
        }
        self.clamp_feed_selection();
    }

    pub(crate) fn apply_digest(&mut self, result: Result<Value, Problem>) {
        match result {
            Ok(value) => match crate::work::routines::parse_digest(&value) {
                Ok(digest) => {
                    self.work.digest = Some(digest);
                    self.work.digest_error = None;
                    self.work.digest_not_ready = None;
                }
                Err(error) => {
                    self.work.digest = None;
                    self.work.digest_error = Some(format!("invalid digest: {error}"));
                }
            },
            Err(problem) if problem.code == "digest_not_ready" => {
                self.work.digest = None;
                self.work.digest_not_ready = Some(problem.message);
                self.work.digest_error = None;
            }
            Err(problem) => self.work.digest_error = Some(problem.text()),
        }
    }
}
