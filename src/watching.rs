use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};

use diff_core::{
    Changes, Fonts, Language, Languages, Liveness, PortError, Repo, Repos, Sequences, Store,
    WatchRecord,
};
use indexmap::IndexMap;
use serde::Serialize;

const SHORT_SHA: usize = 10;

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone)]
struct Built {
    sequences: Sequences,
    json: String,
    drawn_files: Vec<DrawnFile>,
    not_read: Vec<NotRead>,
}

#[derive(Clone, Serialize)]
pub struct NotRead {
    pub path: String,
    pub reason: String,
}

fn not_read(sequences: &Sequences) -> Vec<NotRead> {
    sequences
        .files
        .iter()
        .filter_map(|file| {
            file.not_read.as_ref().map(|reason| NotRead {
                path: file.path.clone(),
                reason: reason.clone(),
            })
        })
        .collect()
}

#[derive(Clone, Serialize)]
pub struct Graph {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Serialize)]
pub struct DrawnFile {
    pub path: String,
    pub graphs: Vec<Graph>,
}

fn drawn_files(sequences: &Sequences) -> Vec<DrawnFile> {
    let drawn_in_order: Vec<_> = sequences
        .sequences
        .iter()
        .filter(|sequence| sequence.added)
        .chain(
            sequences
                .sequences
                .iter()
                .filter(|sequence| !sequence.added),
        )
        .filter(|sequence| !sequence.events.is_empty())
        .collect();
    sequences
        .files
        .iter()
        .map(|file| DrawnFile {
            path: file.path.clone(),
            graphs: drawn_in_order
                .iter()
                .filter(|sequence| sequence.files.contains(&file.path))
                .map(|sequence| Graph {
                    id: sequence.id.clone(),
                    name: sequence.name.clone(),
                })
                .collect(),
        })
        .filter(|file| !file.graphs.is_empty())
        .collect()
}

#[derive(Default)]
struct State {
    branch: String,
    requested: u64,
    built: u64,
    outcome: Option<Result<Arc<Built>, String>>,
    ended: Option<String>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    settled: Condvar,
}

enum Signal {
    Changed,
    Stop,
}

struct Watch {
    record: WatchRecord,
    shared: Arc<Shared>,
    signal: Sender<Signal>,
    _watcher: Box<dyn Send>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.signal.send(Signal::Stop);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Started {
    pub id: String,
    pub folder: String,
    pub baseline: String,
    pub branch: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    pub id: String,
    pub folder: String,
    pub baseline: String,
    pub branch: String,
    pub building: bool,
    pub error: Option<String>,
    pub version: u64,
    pub drawn: bool,
    pub changed: Vec<diff_core::sequences::ChangedFile>,
    pub files: Vec<DrawnFile>,
    pub not_read: Vec<NotRead>,
}

pub struct Ports {
    pub store: Box<dyn Store>,
    pub repos: Box<dyn Repos>,
    pub languages: Box<dyn Languages>,
    pub changes: Box<dyn Changes>,
}

struct Inner {
    ports: Ports,
    watches: Mutex<IndexMap<String, Watch>>,
    observer: Box<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
pub struct Watching {
    inner: Arc<Inner>,
}

fn short(sha: &str) -> String {
    sha.chars().take(SHORT_SHA).collect()
}

fn build(
    repo: &dyn Repo,
    baseline: &str,
    languages: &mut [Box<dyn Language>],
) -> Result<Arc<Built>, String> {
    let sequences = diff_core::build(repo, baseline, languages).map_err(|error| error.0)?;
    let json = serde_json::to_string_pretty(&sequences).map_err(|error| error.to_string())?;
    Ok(Arc::new(Built {
        drawn_files: drawn_files(&sequences),
        not_read: not_read(&sequences),
        json,
        sequences,
    }))
}

fn work(
    inner: Weak<Inner>,
    record: WatchRecord,
    shared: Arc<Shared>,
    signals: Receiver<Signal>,
    repo: Box<dyn Repo>,
    mut languages: Vec<Box<dyn Language>>,
) {
    let ended = loop {
        let Ok(first) = signals.recv() else {
            break "the watch stopped".to_string();
        };
        let pending: Vec<Signal> = std::iter::once(first).chain(signals.try_iter()).collect();
        if pending.iter().any(|signal| matches!(signal, Signal::Stop)) {
            break "the watch stopped".to_string();
        }
        let target = locked(&shared.state).requested;
        let branch = match repo.liveness() {
            Liveness::Gone { reason } => {
                if let Some(inner) = inner.upgrade() {
                    inner.forget(&record.id);
                }
                break reason;
            }
            Liveness::Live { branch } => branch,
        };
        locked(&shared.state).branch = branch;
        observe(&inner);
        let outcome = build(repo.as_ref(), &record.baseline, &mut languages);
        {
            let mut state = locked(&shared.state);
            state.outcome = Some(outcome);
            state.built = target;
        }
        shared.settled.notify_all();
        observe(&inner);
    };
    locked(&shared.state).ended = Some(ended);
    shared.settled.notify_all();
}

fn observe(inner: &Weak<Inner>) {
    if let Some(inner) = inner.upgrade() {
        (inner.observer)();
    }
}

impl Inner {
    fn forget(&self, id: &str) {
        let removed = locked(&self.watches).shift_remove(id);
        let _ = self.ports.store.remove(id);
        drop(removed);
        (self.observer)();
    }
}

impl Watching {
    pub fn new(ports: Ports, observer: Box<dyn Fn() + Send + Sync>) -> Watching {
        Watching {
            inner: Arc::new(Inner {
                ports,
                watches: Mutex::new(IndexMap::new()),
                observer,
            }),
        }
    }

    pub fn restore(&self) -> Result<(), PortError> {
        for record in self.inner.ports.store.watches()? {
            let repo = self
                .inner
                .ports
                .repos
                .open(Path::new(&record.folder), &record.baseline);
            match repo.liveness() {
                Liveness::Gone { .. } => self.inner.ports.store.remove(&record.id)?,
                Liveness::Live { .. } => {
                    if let Err(error) = self.begin(record.clone(), repo) {
                        eprintln!("obelus: watch {} could not restart: {error}", record.id);
                    }
                }
            }
        }
        (self.inner.observer)();
        Ok(())
    }

    fn begin(&self, record: WatchRecord, repo: Box<dyn Repo>) -> Result<(), PortError> {
        let folder = PathBuf::from(&record.folder);
        let shared = Arc::new(Shared::default());
        locked(&shared.state).requested = 1;
        let (signal, signals) = channel();
        let on_change = {
            let shared = shared.clone();
            let signal = signal.clone();
            Box::new(move || {
                locked(&shared.state).requested += 1;
                let _ = signal.send(Signal::Changed);
            })
        };
        let watcher = self.inner.ports.changes.watch(&folder, on_change)?;
        let languages = self.inner.ports.languages.for_folder(&folder);
        let _ = signal.send(Signal::Changed);
        {
            let inner = Arc::downgrade(&self.inner);
            let record = record.clone();
            let shared = shared.clone();
            std::thread::spawn(move || work(inner, record, shared, signals, repo, languages));
        }
        locked(&self.inner.watches).insert(
            record.id.clone(),
            Watch {
                record,
                shared,
                signal,
                _watcher: watcher,
            },
        );
        Ok(())
    }

    pub fn start(&self, folder: &str, baseline: &str) -> Result<Started, PortError> {
        let folder = PathBuf::from(folder)
            .canonicalize()
            .map_err(|error| PortError(format!("{folder}: {error}")))?;
        let baseline = self.inner.ports.repos.resolve(&folder, baseline)?;
        let repo = self.inner.ports.repos.open(&folder, &baseline);
        let branch = match repo.liveness() {
            Liveness::Gone { reason } => return Err(PortError(reason)),
            Liveness::Live { branch } => branch,
        };
        let record = self
            .inner
            .ports
            .store
            .add(&folder.to_string_lossy(), &baseline)?;
        if !locked(&self.inner.watches).contains_key(&record.id) {
            if let Err(error) = self.begin(record.clone(), repo) {
                let _ = self.inner.ports.store.remove(&record.id);
                return Err(error);
            }
            (self.inner.observer)();
        }
        Ok(Started {
            id: record.id,
            folder: record.folder,
            baseline: record.baseline,
            branch,
        })
    }

    pub fn stop(&self, id: &str) -> Result<(), PortError> {
        if !locked(&self.inner.watches).contains_key(id) {
            return Err(PortError(format!("no watch has id {id}")));
        }
        self.inner.forget(id);
        Ok(())
    }

    fn settled(&self, id: &str) -> Result<Arc<Built>, PortError> {
        let (record, shared) = locked(&self.inner.watches)
            .get(id)
            .map(|watch| (watch.record.clone(), watch.shared.clone()))
            .ok_or_else(|| PortError(format!("no watch has id {id}")))?;
        let repo = self
            .inner
            .ports
            .repos
            .open(Path::new(&record.folder), &record.baseline);
        if let Liveness::Gone { reason } = repo.liveness() {
            self.inner.forget(id);
            return Err(PortError(format!("watch {id} stopped: {reason}")));
        }
        let mut state = locked(&shared.state);
        let target = state.requested;
        loop {
            if let Some(reason) = &state.ended {
                return Err(PortError(format!("watch {id} stopped: {reason}")));
            }
            if state.built >= target {
                return match &state.outcome {
                    Some(Ok(built)) => Ok(built.clone()),
                    Some(Err(error)) => Err(PortError(error.clone())),
                    None => Err(PortError(format!("watch {id} has no graph"))),
                };
            }
            state = shared
                .settled
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn latest(&self, id: &str) -> Result<Arc<Built>, PortError> {
        let shared = locked(&self.inner.watches)
            .get(id)
            .map(|watch| watch.shared.clone())
            .ok_or_else(|| PortError(format!("no watch has id {id}")))?;
        let latest = locked(&shared.state).outcome.clone();
        match latest {
            Some(Ok(built)) => Ok(built),
            Some(Err(error)) => Err(PortError(error)),
            None => Err(PortError(format!("watch {id} has no graph yet"))),
        }
    }

    pub fn read_graph(&self, id: &str, file: Option<&str>) -> Result<String, PortError> {
        let built = self.settled(id)?;
        match file {
            None => Ok(built.json.clone()),
            Some(path) => serde_json::to_string_pretty(&built.sequences.through_file(path))
                .map_err(|error| PortError(error.to_string())),
        }
    }

    pub fn draw(&self, id: &str, file: Option<&str>, fonts: Fonts) -> Result<String, PortError> {
        let built = self.settled(id)?;
        Ok(match file {
            None => diff_core::svg(&built.sequences, fonts),
            Some(path) => diff_core::svg(&built.sequences.through_file(path), fonts),
        })
    }

    pub fn diff(&self, id: &str, file: &str) -> Result<String, PortError> {
        let (folder, baseline) = {
            let watches = locked(&self.inner.watches);
            let watch = watches
                .get(id)
                .ok_or_else(|| PortError(format!("no watch has id {id}")))?;
            (watch.record.folder.clone(), watch.record.baseline.clone())
        };
        let repo = self.inner.ports.repos.open(Path::new(&folder), &baseline);
        let patch = repo.patch(file, diff_core::review::REVIEW_CONTEXT_LINES)?;
        serde_json::to_string(&diff_core::review::file_diff(&patch))
            .map_err(|error| PortError(error.to_string()))
    }

    pub fn drawing(&self, id: &str, sequence: &str) -> Result<String, PortError> {
        let built = self.latest(id)?;
        let single = built
            .sequences
            .single(sequence)
            .ok_or_else(|| PortError(format!("watch {id} has no graph {sequence}")))?;
        Ok(diff_core::svg(&single, Fonts::Named))
    }

    pub fn shown(&self) -> Vec<Shown> {
        locked(&self.inner.watches)
            .values()
            .map(|watch| {
                let state = locked(&watch.shared.state);
                let latest = state.outcome.clone();
                Shown {
                    id: watch.record.id.clone(),
                    folder: watch.record.folder.clone(),
                    baseline: short(&watch.record.baseline),
                    branch: state.branch.clone(),
                    building: state.built < state.requested,
                    error: latest.as_ref().and_then(|outcome| outcome.clone().err()),
                    version: state.built,
                    drawn: matches!(latest, Some(Ok(_))),
                    changed: latest
                        .as_ref()
                        .and_then(|outcome| outcome.as_ref().ok())
                        .map(|built| built.sequences.files.clone())
                        .unwrap_or_default(),
                    files: latest
                        .as_ref()
                        .and_then(|outcome| outcome.as_ref().ok())
                        .map(|built| built.drawn_files.clone())
                        .unwrap_or_default(),
                    not_read: latest
                        .and_then(Result::ok)
                        .map(|built| built.not_read.clone())
                        .unwrap_or_default(),
                }
            })
            .collect()
    }
}
