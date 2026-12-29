//! Registered coding workspaces and local Git worktrees.

pub use super::workspace_record::WorkspaceRecord;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::json::Json;
use crate::policy::PolicyGate;

use super::error::CodingError;
use super::git;
use super::policy_allowlist;
use super::{lock, workspace_validate};

pub const INDEX_VERSION: &str = crate::versions::CODING_WORKSPACE_INDEX_VERSION;

pub struct WorkspaceRegistry {
    app_data: PathBuf,
    path: PathBuf,
    records: Mutex<Vec<WorkspaceRecord>>,
}

impl WorkspaceRegistry {
    pub fn open(app_data: &Path) -> Self {
        let path = app_data.join("coding").join("workspaces.json");
        let records = workspace_validate::load_file(&path);
        Self {
            app_data: app_data.to_path_buf(),
            path,
            records: Mutex::new(records),
        }
    }

    pub fn add(
        &self,
        policy: &PolicyGate,
        raw_path: &str,
        name: Option<&str>,
    ) -> Result<WorkspaceRecord, CodingError> {
        let canonical = workspace_validate::validate_workspace(raw_path)?;
        if let Some(existing) = self.find_by_path(&canonical) {
            return Ok(existing);
        }
        let id = format!(
            "ws-{}",
            workspace_validate::short_hash(&canonical.to_string_lossy())
        );
        let now = crate::time::now_rfc3339();
        let record = WorkspaceRecord {
            id: id.clone(),
            name: name
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| workspace_validate::folder_name(&canonical)),
            path: canonical.to_string_lossy().to_string(),
            trusted: false,
            created_at: now.clone(),
            updated_at: now,
            worktree_of: None,
            branch: None,
        };
        policy_allowlist::ensure_workspace_entries(&self.app_data, &id, &canonical)?;
        policy.reload();
        self.insert(record.clone())?;
        Ok(record)
    }

    pub fn add_worktree(
        &self,
        policy: &PolicyGate,
        workspace_id: &str,
        branch: &str,
        base: Option<&str>,
    ) -> Result<WorkspaceRecord, CodingError> {
        let parent = self
            .get(workspace_id)
            .ok_or_else(|| CodingError::new("workspace_not_found", "coding workspace not found"))?;
        let parent_path = PathBuf::from(&parent.path);
        let summary = git::inspect(&parent_path);
        if !summary.is_repo {
            return Err(CodingError::new(
                "git_not_repository",
                "this workspace is not a Git repository",
            ));
        }
        let root = summary
            .root
            .ok_or_else(|| CodingError::new("git_not_repository", "Git root is unavailable"))?;
        let app_data = self.app_data.clone();
        let safe_branch = branch.replace(['/', '\\'], "-");
        let path = app_data
            .join("coding")
            .join("worktrees")
            .join(&parent.id)
            .join(&safe_branch);
        let base_ref = base.unwrap_or("HEAD");
        git::worktree_add(&root, &path, branch, base_ref)?;
        let canonical = std::fs::canonicalize(&path)
            .map_err(|error| CodingError::new("git_failed", error.to_string()))?;
        let id = format!(
            "wt-{}",
            workspace_validate::short_hash(&canonical.to_string_lossy())
        );
        let now = crate::time::now_rfc3339();
        let record = WorkspaceRecord {
            id: id.clone(),
            name: format!("{} ({})", parent.name, branch),
            path: canonical.to_string_lossy().to_string(),
            trusted: parent.trusted,
            created_at: now.clone(),
            updated_at: now,
            worktree_of: Some(parent.id.clone()),
            branch: Some(branch.to_string()),
        };
        policy_allowlist::ensure_workspace_entries(&app_data, &id, &canonical)?;
        policy.reload();
        self.insert(record.clone())?;
        Ok(record)
    }

    pub fn set_trusted(
        &self,
        workspace_id: &str,
        trusted: bool,
    ) -> Result<WorkspaceRecord, CodingError> {
        let updated = {
            let mut records = lock(&self.records);
            let record = records
                .iter_mut()
                .find(|record| record.id == workspace_id)
                .ok_or_else(|| {
                    CodingError::new("workspace_not_found", "coding workspace not found")
                })?;
            record.trusted = trusted;
            record.updated_at = crate::time::now_rfc3339();
            record.clone()
        };
        self.persist()?;
        Ok(updated)
    }

    pub fn get(&self, workspace_id: &str) -> Option<WorkspaceRecord> {
        lock(&self.records)
            .iter()
            .find(|record| record.id == workspace_id)
            .cloned()
    }

    pub fn list(&self) -> Vec<WorkspaceRecord> {
        let mut records = lock(&self.records).clone();
        records.sort_by(|left, right| right.updated_at.cmp(&left.updated_at));
        records
    }

    pub fn view(&self, record: &WorkspaceRecord) -> Json {
        let path = PathBuf::from(&record.path);
        let summary = git::inspect(&path);
        Json::object(vec![
            ("id", Json::string(&record.id)),
            ("name", Json::string(&record.name)),
            ("path", Json::string(&record.path)),
            ("trusted", Json::from(record.trusted)),
            ("created_at", Json::string(&record.created_at)),
            ("updated_at", Json::string(&record.updated_at)),
            ("worktree_of", Json::from(record.worktree_of.clone())),
            ("branch", Json::from(record.branch.clone())),
            ("exists", Json::from(path.is_dir())),
            (
                "git",
                Json::object(vec![
                    ("is_repo", Json::from(summary.is_repo)),
                    (
                        "root",
                        Json::from(summary.root.map(|root| root.to_string_lossy().to_string())),
                    ),
                    ("branch", Json::from(summary.branch)),
                    ("head", Json::from(summary.head)),
                    ("ahead", Json::from(summary.ahead)),
                    ("behind", Json::from(summary.behind)),
                    ("clean", Json::from(summary.clean)),
                    ("changed_files", Json::from(summary.files.len())),
                    ("error", Json::from(summary.error)),
                ]),
            ),
        ])
    }

    fn find_by_path(&self, canonical: &Path) -> Option<WorkspaceRecord> {
        lock(&self.records)
            .iter()
            .find(|record| Path::new(&record.path) == canonical)
            .cloned()
    }

    fn insert(&self, record: WorkspaceRecord) -> Result<(), CodingError> {
        {
            let mut records = lock(&self.records);
            records.retain(|item| item.id != record.id);
            records.push(record);
        }
        self.persist()
    }

    fn persist(&self) -> Result<(), CodingError> {
        let records = lock(&self.records).clone();
        let document = Json::object(vec![
            ("schema_version", Json::string(INDEX_VERSION)),
            (
                "workspaces",
                Json::Array(records.iter().map(WorkspaceRecord::to_json).collect()),
            ),
        ]);
        crate::supervisor::paths::write_atomic(&self.path, &format!("{document}\n")).map_err(
            |error| CodingError::backend(format!("cannot persist coding workspaces: {error}")),
        )
    }
}
