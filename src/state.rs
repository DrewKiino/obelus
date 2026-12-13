use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::common::error::AppError;
use crate::domain::diff::DiffView;
use crate::domain::ids::{SnapshotId, ViewId};
use crate::domain::repo::Repo;
use crate::domain::status::StatusSnapshot;

#[derive(Default)]
pub struct DiffViews {
    pub last_id: u32,
    pub held: HashMap<ViewId, DiffView>,
}

impl DiffViews {
    pub fn next_id(&mut self) -> ViewId {
        self.last_id += 1;
        ViewId(self.last_id)
    }
}

#[derive(Default)]
pub struct StatusSnapshots {
    pub last_id: u32,
    pub current: Option<StatusSnapshot>,
}

impl StatusSnapshots {
    pub fn next_id(&mut self) -> SnapshotId {
        self.last_id += 1;
        SnapshotId(self.last_id)
    }
}

#[derive(Clone, Default)]
pub struct AppState {
    pub repo: Arc<Mutex<Option<Repo>>>,
    pub status: Arc<Mutex<StatusSnapshots>>,
    pub views: Arc<Mutex<DiffViews>>,
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl AppState {
    pub fn open_repo(&self) -> Result<Repo, AppError> {
        held(&self.repo).clone().ok_or(AppError::NoRepo)
    }

    pub fn set_repo(&self, repo: Repo) {
        *held(&self.repo) = Some(repo);
        *held(&self.status) = StatusSnapshots::default();
        *held(&self.views) = DiffViews::default();
    }

    pub fn status(&self) -> MutexGuard<'_, StatusSnapshots> {
        held(&self.status)
    }

    pub fn views(&self) -> MutexGuard<'_, DiffViews> {
        held(&self.views)
    }
}
