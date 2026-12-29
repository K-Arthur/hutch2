//! Public coding workspace API methods.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::json::Json;

use super::CodingWorkspace;
use super::CreateSessionRequest;
use super::engine::EngineId;
use super::error::CodingError;
use super::runtime;
use super::runtime_live;
use super::runtime_open;
use super::runtime_turn;
use super::workspace;
use super::{checks, git_commit, git_ops, lock, pool, views};

impl CodingWorkspace {
    pub fn engine_list(&self) -> Json {
        views::engine_list(self)
    }

    pub fn probe_engine(self: &Arc<Self>, id: &str) -> Result<Json, CodingError> {
        runtime_open::probe_engine(self, EngineId::parse(id)?)
    }

    pub fn workspaces_json(&self) -> Json {
        views::workspaces_json(self)
    }

    pub fn add_workspace(&self, path: &str, name: Option<&str>) -> Result<Json, CodingError> {
        let record = self.workspaces.add(&self.policy, path, name)?;
        Ok(self.workspace_view(&record))
    }

    pub fn set_workspace_trusted(&self, id: &str, trusted: bool) -> Result<Json, CodingError> {
        let record = self.workspaces.set_trusted(id, trusted)?;
        Ok(self.workspace_view(&record))
    }

    pub fn add_worktree(
        &self,
        id: &str,
        branch: &str,
        base: Option<&str>,
    ) -> Result<Json, CodingError> {
        let record = self
            .workspaces
            .add_worktree(&self.policy, id, branch, base)?;
        Ok(self.workspace_view(&record))
    }

    pub fn workspace_view(&self, record: &workspace::WorkspaceRecord) -> Json {
        views::workspace_view(self, record)
    }

    pub fn workspace_json(&self, id: &str) -> Result<Json, CodingError> {
        let record = self
            .workspaces
            .get(id)
            .ok_or_else(|| CodingError::new("workspace_not_found", "coding workspace not found"))?;
        Ok(views::workspace_view(self, &record))
    }

    pub fn session_last_run(&self, session_id: &str) -> Result<Option<String>, CodingError> {
        let record = self
            .sessions
            .get(session_id)
            .ok_or_else(|| CodingError::new("session_not_found", "coding session not found"))?;
        Ok(record.last_run_id)
    }

    pub fn sessions_json(&self, workspace_id: Option<&str>) -> Json {
        views::sessions_json(self, workspace_id)
    }

    pub fn create_session(
        self: &Arc<Self>,
        request: CreateSessionRequest,
    ) -> Result<Json, CodingError> {
        runtime::create_session(self, request)
    }

    pub fn session_view(&self, session_id: &str) -> Result<Json, CodingError> {
        views::session_view(self, session_id)
    }

    pub fn resume_session(self: &Arc<Self>, session_id: &str) -> Result<Json, CodingError> {
        runtime_live::resume_session(self, session_id)
    }

    pub fn send_message(
        self: &Arc<Self>,
        session_id: &str,
        prompt: &str,
    ) -> Result<Json, CodingError> {
        runtime_turn::send_message(self, session_id, prompt)
    }

    pub fn cancel_session(self: &Arc<Self>, session_id: &str) -> Result<Json, CodingError> {
        runtime_turn::cancel_session(self, session_id)
    }

    pub fn set_session_mode(
        self: &Arc<Self>,
        session_id: &str,
        mode: &str,
    ) -> Result<Json, CodingError> {
        runtime_open::set_session_mode(self, session_id, mode)
    }

    pub fn cancel_run(&self, run_id: &str) -> bool {
        runtime_turn::cancel_run(self, run_id)
    }

    pub fn start_checks(self: &Arc<Self>, session_id: &str) -> Result<Json, CodingError> {
        checks::start_checks(self, session_id)
    }

    pub fn session_checks_config(&self, session_id: &str) -> Result<Json, CodingError> {
        checks::session_config(self, session_id)
    }

    pub fn session_checks_latest(&self, session_id: &str) -> Result<Json, CodingError> {
        checks::session_latest(self, session_id)
    }

    pub fn workspace_changes(&self, id: &str) -> Result<Json, CodingError> {
        git_ops::workspace_changes(self, id)
    }

    pub fn session_changes(&self, session_id: &str) -> Result<Json, CodingError> {
        git_ops::session_changes(self, session_id)
    }

    pub fn commit_workspace(
        self: &Arc<Self>,
        id: &str,
        message: &str,
        files: Option<&[String]>,
    ) -> Result<Json, CodingError> {
        git_commit::commit_workspace(self, id, message, files)
    }

    pub fn shutdown(&self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let _ = self.policy.withdraw_all("daemon stopped");
        pool::reap_all(self);
        let joins: Vec<std::thread::JoinHandle<()>> = {
            let mut guard = lock(&self.turn_joins);
            guard.drain(..).collect()
        };
        for join in joins {
            let _ = join.join();
        }
    }
}
