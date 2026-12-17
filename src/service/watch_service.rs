use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, Weak};

use draw::Fonts;
use indexmap::IndexMap;
use uml::{
    Changes, Highlighter, Language, Languages, Liveness, PortError, Range, Repo, Repos, Store,
    WatchRecord,
};

use crate::api::dto::shown::{Shown, Started};
use crate::common::lock::{locked, waited};
use crate::domain::build::Built;
use crate::domain::watch::{Shared, SharedLanguages, Signal, Watch};

const SHORT_SHA: usize = 10;

pub struct Ports {
    pub store: Box<dyn Store>,
    pub repos: Box<dyn Repos>,
    pub languages: Box<dyn Languages>,
    pub changes: Box<dyn Changes>,
    pub highlighter: Box<dyn Highlighter>,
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

fn build(repo: &dyn Repo, languages: &mut [Box<dyn Language>]) -> Result<Arc<Built>, String> {
    let floor = repo.floor().map_err(|error| error.0)?;
    let sequences = uml::build(repo, &floor, languages).map_err(|error| error.0)?;
    Built::of(sequences).map(Arc::new)
}

fn range_shown(range: &Range, floor: Option<&str>) -> String {
    let floor = match (&range.floor, floor) {
        (Some(floor), _) => short(floor),
        (None, Some(pushed)) => format!("{} (pushed)", short(pushed)),
        (None, None) => "the pushed commit".to_string(),
    };
    match &range.ceiling {
        None => format!("since {floor}"),
        Some(ceiling) => format!("{floor}..{}", short(ceiling)),
    }
}

fn work(
    inner: Weak<Inner>,
    record: WatchRecord,
    shared: Arc<Shared>,
    signals: Receiver<Signal>,
    languages: SharedLanguages,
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
        let Some(repo) = inner.upgrade().map(|inner| {
            inner
                .ports
                .repos
                .open(Path::new(&record.folder), &record.range)
        }) else {
            break "the watch stopped".to_string();
        };
        let branch = match repo.liveness() {
            Liveness::Gone { reason } => {
                if let Some(inner) = inner.upgrade() {
                    inner.forget(&record.id);
                }
                break reason;
            }
            Liveness::Live { branch } => branch,
        };
        {
            let mut state = locked(&shared.state);
            state.branch = branch;
            state.floor = repo.floor().ok();
        }
        observe(&inner);
        let outcome = build(repo.as_ref(), &mut locked(&languages));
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

fn started(record: WatchRecord, repo: &dyn Repo, branch: String) -> Started {
    Started {
        id: record.id,
        folder: record.folder,
        floor: repo.floor().ok(),
        ceiling: record.range.ceiling,
        branch,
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
                .open(Path::new(&record.folder), &record.range);
            match repo.liveness() {
                Liveness::Gone { .. } => self.inner.ports.store.remove(&record.id)?,
                Liveness::Live { .. } => {
                    if let Err(error) = self.begin(record.clone(), repo.as_ref()) {
                        eprintln!("obelus: watch {} could not restart: {error}", record.id);
                    }
                }
            }
        }
        (self.inner.observer)();
        Ok(())
    }

    fn begin(&self, record: WatchRecord, repo: &dyn Repo) -> Result<(), PortError> {
        let folder = PathBuf::from(&record.folder);
        let reading_folder = repo.reading_folder()?;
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
        let languages: SharedLanguages = Arc::new(Mutex::new(
            self.inner.ports.languages.for_folder(&reading_folder),
        ));
        let _ = signal.send(Signal::Changed);
        {
            let inner = Arc::downgrade(&self.inner);
            let record = record.clone();
            let shared = shared.clone();
            let languages = languages.clone();
            std::thread::spawn(move || work(inner, record, shared, signals, languages));
        }
        locked(&self.inner.watches).insert(
            record.id.clone(),
            Watch {
                record,
                shared,
                signal,
                languages,
                _watcher: watcher,
            },
        );
        Ok(())
    }

    pub fn start(&self, folder: &str, baseline: &str) -> Result<Started, PortError> {
        let folder = PathBuf::from(folder)
            .canonicalize()
            .map_err(|error| PortError(format!("{folder}: {error}")))?;
        let range = Range {
            floor: Some(self.inner.ports.repos.resolve(&folder, baseline)?),
            ceiling: None,
        };
        let repo = self.inner.ports.repos.open(&folder, &range);
        let branch = match repo.liveness() {
            Liveness::Gone { reason } => return Err(PortError(reason)),
            Liveness::Live { branch } => branch,
        };
        let record = self
            .inner
            .ports
            .store
            .add(&folder.to_string_lossy(), &range)?;
        if !locked(&self.inner.watches).contains_key(&record.id) {
            if let Err(error) = self.begin(record.clone(), repo.as_ref()) {
                let _ = self.inner.ports.store.remove(&record.id);
                return Err(error);
            }
            (self.inner.observer)();
        }
        Ok(started(record, repo.as_ref(), branch))
    }

    pub fn set_range(
        &self,
        id: &str,
        floor: Option<&str>,
        ceiling: Option<&str>,
    ) -> Result<Started, PortError> {
        let (record, _) = self.record_of(id)?;
        let folder = PathBuf::from(&record.folder);
        let resolved = |revision: Option<&str>| {
            revision
                .map(|revision| self.inner.ports.repos.resolve(&folder, revision))
                .transpose()
        };
        let record = WatchRecord {
            range: Range {
                floor: resolved(floor)?,
                ceiling: resolved(ceiling)?,
            },
            ..record
        };
        let repo = self.inner.ports.repos.open(&folder, &record.range);
        let branch = match repo.liveness() {
            Liveness::Gone { reason } => return Err(PortError(reason)),
            Liveness::Live { branch } => branch,
        };
        repo.floor()?;
        self.inner.ports.store.set_range(id, &record.range)?;
        let replaced = locked(&self.inner.watches).shift_remove(id);
        drop(replaced);
        if let Err(error) = self.begin(record.clone(), repo.as_ref()) {
            self.inner.forget(id);
            return Err(error);
        }
        (self.inner.observer)();
        Ok(started(record, repo.as_ref(), branch))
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
            .open(Path::new(&record.folder), &record.range);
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
            state = waited(&shared.settled, state);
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
            None => draw::svg(&built.sequences, fonts),
            Some(path) => draw::svg(&built.sequences.through_file(path), fonts),
        })
    }

    pub fn diff(&self, id: &str, file: &str) -> Result<String, PortError> {
        let (record, _) = self.record_of(id)?;
        let repo = self
            .inner
            .ports
            .repos
            .open(Path::new(&record.folder), &record.range);
        let patch = repo.patch(file, diff::review::REVIEW_CONTEXT_LINES)?;
        let mut diff = diff::review::file_diff(&patch);
        let tokens_of = |lines: Option<Vec<String>>| {
            lines
                .map(|lines| self.inner.ports.highlighter.tokens(file, &lines.join("\n")))
                .unwrap_or_default()
        };
        diff::review::paint(
            &mut diff,
            &tokens_of(repo.baseline_lines(file)?),
            &tokens_of(repo.folder_lines(file)?),
        );
        serde_json::to_string(&diff).map_err(|error| PortError(error.to_string()))
    }

    fn record_of(&self, id: &str) -> Result<(WatchRecord, SharedLanguages), PortError> {
        locked(&self.inner.watches)
            .get(id)
            .map(|watch| (watch.record.clone(), watch.languages.clone()))
            .ok_or_else(|| PortError(format!("no watch has id {id}")))
    }

    pub fn places(
        &self,
        id: &str,
        file: &str,
        line: u32,
        column: u32,
    ) -> Result<String, PortError> {
        let (_, languages) = self.record_of(id)?;
        let mut languages = locked(&languages);
        let language = languages
            .iter_mut()
            .find(|language| language.owns(file))
            .ok_or_else(|| PortError(format!("no language server reads {file}")))?;
        let places = language.places(file, line, column)?;
        serde_json::to_string(&places).map_err(|error| PortError(error.to_string()))
    }

    pub fn file(&self, id: &str, file: &str) -> Result<String, PortError> {
        let (record, _) = self.record_of(id)?;
        let repo = self
            .inner
            .ports
            .repos
            .open(Path::new(&record.folder), &record.range);
        let folder = repo.reading_folder()?;
        let inside = folder
            .join(file)
            .canonicalize()
            .ok()
            .zip(folder.canonicalize().ok())
            .is_some_and(|(path, folder)| path.starts_with(folder));
        if !inside {
            return Err(PortError(format!(
                "{file} is not a file in the watched folder"
            )));
        }
        let lines = repo
            .folder_lines(file)?
            .ok_or_else(|| PortError(format!("{file} could not be read as text")))?;
        let tokens = self.inner.ports.highlighter.tokens(file, &lines.join("\n"));
        serde_json::to_string(&serde_json::json!({ "lines": lines, "tokens": tokens }))
            .map_err(|error| PortError(error.to_string()))
    }

    pub fn components(&self, id: &str) -> Result<String, PortError> {
        let built = self.latest(id)?;
        Ok(draw::components_svg(&built.sequences, Fonts::Named))
    }

    pub fn drawing(&self, id: &str, sequence: &str) -> Result<String, PortError> {
        let built = self.latest(id)?;
        let single = built
            .sequences
            .single(sequence)
            .ok_or_else(|| PortError(format!("watch {id} has no graph {sequence}")))?;
        Ok(draw::svg(&single, Fonts::Named))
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
                    range: range_shown(&watch.record.range, state.floor.as_deref()),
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
