use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use crate::common::error::AppError;
use crate::domain::commit::Commit;
use crate::domain::diff::DiffView;
use crate::domain::ids::{SnapshotId, ViewId};
use crate::domain::repo::Repo;
use crate::domain::status::StatusSnapshot;
use crate::infra::watcher::{watch, ChangeArea, RepoWatcher};

const HELD_VIEWS: u32 = 4;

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

    pub fn hold(&mut self, view: DiffView) {
        let oldest_kept = view.id.0.saturating_sub(HELD_VIEWS - 1);
        self.held.retain(|id, _| id.0 >= oldest_kept);
        self.held.insert(view.id, view);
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

#[derive(Default)]
pub struct HistoryCache {
    pub refs_signature: Vec<u8>,
    pub commits: Vec<Commit>,
}

pub type ChangeListener = Arc<dyn Fn(Vec<ChangeArea>) + Send + Sync>;

#[derive(Clone, Default)]
pub struct AppState {
    pub repo: Arc<Mutex<Option<Repo>>>,
    pub status: Arc<Mutex<StatusSnapshots>>,
    pub views: Arc<Mutex<DiffViews>>,
    pub history: Arc<Mutex<HistoryCache>>,
    pub watcher: Arc<Mutex<Option<RepoWatcher>>>,
    pub change_listener: Arc<OnceLock<ChangeListener>>,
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
        *held(&self.history) = HistoryCache::default();
        self.start_watching();
    }

    pub fn listen_for_changes(&self, listener: ChangeListener) {
        if self.change_listener.set(listener).is_ok() {
            self.start_watching();
        }
    }

    fn start_watching(&self) {
        let Some(listener) = self.change_listener.get().cloned() else { return };
        let Some(repo) = held(&self.repo).clone() else { return };
        let started = watch(&repo.root, &repo.git_dir, move |areas| listener(areas));
        match started {
            Ok(watcher) => *held(&self.watcher) = Some(watcher),
            Err(error) => eprintln!("obelus: {error}"),
        }
    }

    pub fn status(&self) -> MutexGuard<'_, StatusSnapshots> {
        held(&self.status)
    }

    pub fn views(&self) -> MutexGuard<'_, DiffViews> {
        held(&self.views)
    }

    pub fn history(&self) -> MutexGuard<'_, HistoryCache> {
        held(&self.history)
    }
}
