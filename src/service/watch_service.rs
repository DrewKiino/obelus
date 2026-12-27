use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, Weak};

use draw::Fonts;
use indexmap::IndexMap;
use uml::{Listed, PortError};

use crate::api::dto::history::{HistoryCommit, HistoryPage};
use crate::api::dto::shown::{Shown, Started};
use crate::domain::build::Built;
use crate::domain::graph::{LaidOutCommit, OwnFirst, laid_out_rows, own_first};
use crate::domain::ports::{
    Changes, Checkout, Comparison, Highlighter, Histories, Languages, Liveness, Logged, Repos,
    Store, WatchRecord,
};
use crate::domain::review::{REVIEW_CONTEXT_LINES, paint};
use crate::domain::watch::{Reading, Shared, SharedLanguages, Signal, Watch};
use language_servers::{locked, waited};

pub struct Ports {
    pub store: Box<dyn Store>,
    pub repos: Box<dyn Repos>,
    pub languages: Box<dyn Languages>,
    pub changes: Box<dyn Changes>,
    pub highlighter: Box<dyn Highlighter>,
    pub histories: Box<dyn Histories>,
}

struct History {
    signature: Vec<u8>,
    logged: Logged,
    commits: Vec<HistoryCommit>,
    lanes: u32,
    own: usize,
}

const KEPT_BUILDS: usize = 32;

struct Inner {
    ports: Ports,
    watches: Mutex<IndexMap<String, Watch>>,
    histories: Mutex<IndexMap<String, Arc<History>>>,
    kept: Mutex<IndexMap<String, Arc<Built>>>,
    streamed: Mutex<IndexMap<String, Arc<AtomicBool>>>,
    readings: Mutex<IndexMap<u64, PathBuf>>,
    serials: AtomicU64,
    observer: Box<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
pub struct Watching {
    inner: Arc<Inner>,
}

fn build(
    repo: &dyn Checkout,
    reading: &mut Reading,
    inner: &Weak<Inner>,
    listed: Listed,
) -> Result<Arc<Built>, String> {
    let inner = inner
        .upgrade()
        .ok_or_else(|| "the watch stopped".to_string())?;
    read_in(&inner, repo, reading).map_err(|error| error.0)?;
    let change_set =
        uml::change_set(repo, &mut reading.languages, listed).map_err(|error| error.0)?;
    Built::of(change_set).map(Arc::new)
}

fn read_in(inner: &Inner, repo: &dyn Checkout, reading: &mut Reading) -> Result<(), PortError> {
    let folder = {
        let mut readings = locked(&inner.readings);
        if reading.halt.halted() {
            return Err(PortError("the watch stopped".to_string()));
        }
        let folder = repo.reading_folder()?;
        readings.insert(reading.serial, folder.clone());
        folder
    };
    if reading.folder.as_ref() != Some(&folder) {
        reading.languages = inner.ports.languages.for_folder(&folder, &reading.halt);
        reading.folder = Some(folder);
    }
    Ok(())
}

fn inside(folder: &Path, file: &str) -> bool {
    let relative = Path::new(file);
    let plain = relative
        .components()
        .all(|component| matches!(component, Component::Normal(_)));
    let resolved_inside = match folder.join(relative).canonicalize() {
        Ok(path) => folder
            .canonicalize()
            .is_ok_and(|folder| path.starts_with(folder)),
        Err(_) => true,
    };
    plain && resolved_inside
}

fn comparison_shown(comparison: &Comparison, compared: Option<&str>) -> String {
    match compared {
        Some(compared) => format!("{} ({compared})", comparison.label()),
        None => comparison.label(),
    }
}

fn shown_of(watch: &Watch) -> Shown {
    let state = locked(&watch.shared.state);
    let latest = state
        .outcome
        .clone()
        .filter(|_| state.built == state.listed);
    let listing_error = match &state.files {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    Shown {
        id: watch.record.id.clone(),
        folder: watch.record.folder.clone(),
        range: comparison_shown(&watch.record.comparison, state.compared.as_deref()),
        comparison: watch.record.comparison.clone(),
        branch: state.branch.clone(),
        building: state.answered < state.requested,
        error: listing_error.or_else(|| latest.as_ref().and_then(|outcome| outcome.clone().err())),
        version: state.listed,
        mapped: state.built,
        drawn: matches!(state.outcome, Some(Ok(_))),
        changed: match &state.files {
            Some(Ok(files)) => files.as_ref().clone(),
            _ => Vec::new(),
        },
        not_read: latest
            .and_then(Result::ok)
            .map(|built| built.not_read.clone())
            .unwrap_or_default(),
        ..Shown::default()
    }
}

fn opened(inner: &Inner, record: &WatchRecord) -> Box<dyn Checkout> {
    inner
        .ports
        .repos
        .open(Path::new(&record.folder), &record.comparison)
}

fn history_of(signature: Vec<u8>, logged: Logged) -> History {
    let logged_order: Vec<LaidOutCommit> = logged
        .commits
        .iter()
        .map(|commit| LaidOutCommit {
            id: &commit.id,
            parents: &commit.parents,
        })
        .collect();
    let OwnFirst {
        order,
        own,
        on_head,
    } = own_first(
        &logged_order,
        logged.head.as_deref(),
        logged.default.as_deref(),
    );
    let own_ids: HashSet<&str> = order[..own]
        .iter()
        .map(|&index| logged.commits[index].id.as_str())
        .collect();
    let drawn_parents: Vec<Vec<String>> = order
        .iter()
        .enumerate()
        .map(|(position, &index)| {
            let parents = &logged.commits[index].parents;
            if position < own {
                return parents.clone();
            }
            parents
                .iter()
                .filter(|parent| !own_ids.contains(parent.as_str()))
                .cloned()
                .collect()
        })
        .collect();
    let laid_out: Vec<LaidOutCommit> = order
        .iter()
        .zip(&drawn_parents)
        .map(|(&index, parents)| LaidOutCommit {
            id: &logged.commits[index].id,
            parents,
        })
        .collect();
    let rows = laid_out_rows(&laid_out);
    let lanes = rows
        .iter()
        .flat_map(|row| {
            std::iter::once(row.column).chain(
                row.edges
                    .iter()
                    .flat_map(|edge| [edge.from_column, edge.to_column]),
            )
        })
        .max()
        .map_or(0, |widest| widest + 1);
    let commits = order
        .iter()
        .zip(rows)
        .map(|(&index, graph)| {
            let commit = &logged.commits[index];
            HistoryCommit {
                id: commit.id.clone(),
                parents: commit.parents.clone(),
                subject: commit.subject.clone(),
                author: commit.author.clone(),
                time: commit.time,
                refs: commit.refs.clone(),
                graph,
                on_head: on_head[index],
            }
        })
        .collect();
    History {
        signature,
        logged: Logged {
            commits: Vec::new(),
            ..logged
        },
        commits,
        lanes,
        own,
    }
}

fn work(
    inner: Weak<Inner>,
    record: WatchRecord,
    shared: Arc<Shared>,
    signals: Receiver<Signal>,
    languages: SharedLanguages,
) {
    let mut built_commits: Option<String> = None;
    let ended = loop {
        let Ok(first) = signals.recv() else {
            break "the watch stopped".to_string();
        };
        let pending: Vec<Signal> = std::iter::once(first).chain(signals.try_iter()).collect();
        if pending.iter().any(|signal| matches!(signal, Signal::Stop)) {
            break "the watch stopped".to_string();
        }
        let target = locked(&shared.state).requested;
        let Some(repo) = inner
            .upgrade()
            .map(|inner| Arc::<dyn Checkout>::from(opened(&inner, &record)))
        else {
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
        let fixed_commits = repo.fixed_commits();
        if fixed_commits.is_some() && fixed_commits == built_commits {
            {
                let mut state = locked(&shared.state);
                state.branch = branch;
                state.answered = target;
            }
            shared.settled.notify_all();
            observe(&inner);
            continue;
        }
        {
            let mut state = locked(&shared.state);
            state.branch = branch;
            state.compared = repo.compared().ok();
        }
        observe(&inner);
        let listing = uml::listed(repo.as_ref()).map_err(|error| error.0);
        {
            let mut state = locked(&shared.state);
            state.files = Some(
                listing
                    .as_ref()
                    .map(|listed| Arc::new(listed.files.clone()))
                    .map_err(Clone::clone),
            );
            state.snapshot = Some(repo.clone());
            state.listed = target;
        }
        shared.settled.notify_all();
        observe(&inner);
        let kept_key = fixed_commits
            .as_ref()
            .map(|commits| format!("{}\n{commits}", record.folder));
        let kept = kept_key
            .as_deref()
            .and_then(|key| inner.upgrade()?.kept_build(key));
        let outcome = listing.and_then(|listed| match kept {
            Some(built) => Ok(built),
            None => build(repo.as_ref(), &mut locked(&languages), &inner, listed),
        });
        if let (Some(key), Ok(built), Some(inner)) = (kept_key, &outcome, inner.upgrade())
            && built.not_read.is_empty()
        {
            inner.keep_build(key, built.clone());
        }
        built_commits = fixed_commits.filter(|_| outcome.is_ok());
        {
            let mut state = locked(&shared.state);
            state.outcome = Some(outcome);
            state.built = target;
            state.answered = target;
        }
        shared.settled.notify_all();
        observe(&inner);
        if let Some(inner) = inner.upgrade() {
            inner.remove_unused_exports();
        }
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
    fn remove_unused_exports(&self) {
        let readings = locked(&self.readings);
        let in_use: Vec<PathBuf> = readings.values().cloned().collect();
        self.ports.repos.remove_exports(&in_use);
    }

    fn release_reading(&self, serial: u64) {
        locked(&self.readings).shift_remove(&serial);
    }

    fn kept_build(&self, key: &str) -> Option<Arc<Built>> {
        let mut kept = locked(&self.kept);
        let built = kept.shift_remove(key)?;
        kept.insert(key.to_string(), built.clone());
        Some(built)
    }

    fn keep_build(&self, key: String, built: Arc<Built>) {
        let mut kept = locked(&self.kept);
        kept.shift_remove(&key);
        kept.insert(key, built);
        if kept.len() > KEPT_BUILDS {
            kept.shift_remove_index(0);
        }
    }

    fn streamed_flag(&self, id: &str) -> Arc<AtomicBool> {
        locked(&self.streamed)
            .entry(id.to_string())
            .or_default()
            .clone()
    }

    fn forget(&self, id: &str) {
        locked(&self.streamed).shift_remove(id);
        let removed = locked(&self.watches).shift_remove(id);
        let _ = self.ports.store.remove(id);
        if let Some(watch) = removed {
            let serial = watch.serial;
            drop(watch);
            self.release_reading(serial);
            self.remove_unused_exports();
        }
        (self.observer)();
    }
}

fn started(record: WatchRecord, repo: &dyn Checkout, branch: String) -> Started {
    Started {
        id: record.id,
        folder: record.folder,
        comparison: record.comparison,
        compared: repo.compared().ok(),
        branch,
    }
}

impl Watching {
    pub fn new(ports: Ports, observer: Box<dyn Fn() + Send + Sync>) -> Watching {
        Watching {
            inner: Arc::new(Inner {
                ports,
                watches: Mutex::new(IndexMap::new()),
                histories: Mutex::new(IndexMap::new()),
                kept: Mutex::new(IndexMap::new()),
                streamed: Mutex::new(IndexMap::new()),
                readings: Mutex::new(IndexMap::new()),
                serials: AtomicU64::new(0),
                observer,
            }),
        }
    }

    pub fn restore(&self) -> Result<(), PortError> {
        for record in self.inner.ports.store.watches()? {
            let repo = opened(&self.inner, &record);
            match repo.liveness() {
                Liveness::Gone { .. } => self.inner.ports.store.remove(&record.id)?,
                Liveness::Live { .. } => {
                    if let Err(error) = self.begin(record.clone()) {
                        eprintln!("obelus: watch {} could not restart: {error}", record.id);
                    }
                }
            }
        }
        (self.inner.observer)();
        Ok(())
    }

    fn begin(&self, record: WatchRecord) -> Result<(), PortError> {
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
        let watcher = self.inner.ports.changes.watch(
            &folder,
            self.inner.streamed_flag(&record.id),
            on_change,
        )?;
        let reading = Reading {
            serial: self.inner.serials.fetch_add(1, Ordering::Relaxed),
            ..Reading::default()
        };
        let halt = reading.halt.clone();
        let serial = reading.serial;
        let languages: SharedLanguages = Arc::new(Mutex::new(reading));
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
                halt,
                serial,
                _watcher: watcher,
            },
        );
        Ok(())
    }

    pub fn start(&self, folder: &str, comparison: &Comparison) -> Result<Started, PortError> {
        let folder = PathBuf::from(folder)
            .canonicalize()
            .map_err(|error| PortError(format!("{folder}: {error}")))?;
        let repo = self.inner.ports.repos.open(&folder, comparison);
        let branch = match repo.liveness() {
            Liveness::Gone { reason } => return Err(PortError(reason)),
            Liveness::Live { branch } => branch,
        };
        repo.compared()?;
        let record = self
            .inner
            .ports
            .store
            .add(&folder.to_string_lossy(), comparison)?;
        if !locked(&self.inner.watches).contains_key(&record.id) {
            if let Err(error) = self.begin(record.clone()) {
                let _ = self.inner.ports.store.remove(&record.id);
                return Err(error);
            }
            (self.inner.observer)();
        }
        Ok(started(record, repo.as_ref(), branch))
    }

    pub fn set_diff(&self, id: &str, comparison: &Comparison) -> Result<Started, PortError> {
        let (record, _) = self.record_of(id)?;
        let record = WatchRecord {
            comparison: comparison.clone(),
            ..record
        };
        let repo = opened(&self.inner, &record);
        let branch = match repo.liveness() {
            Liveness::Gone { reason } => return Err(PortError(reason)),
            Liveness::Live { branch } => branch,
        };
        repo.compared()?;
        self.inner.ports.store.set_diff(id, comparison)?;
        let replaced = locked(&self.inner.watches).shift_remove(id);
        if let Some(watch) = replaced {
            let serial = watch.serial;
            drop(watch);
            self.inner.release_reading(serial);
        }
        if let Err(error) = self.begin(record.clone()) {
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

    fn shared_of(&self, id: &str) -> Result<Arc<Shared>, PortError> {
        locked(&self.inner.watches)
            .get(id)
            .map(|watch| watch.shared.clone())
            .ok_or_else(|| PortError(format!("no watch has id {id}")))
    }

    fn snapshot(&self, id: &str) -> Result<Arc<dyn Checkout>, PortError> {
        let shared = self.shared_of(id)?;
        let mut state = locked(&shared.state);
        loop {
            if let Some(reason) = &state.ended {
                return Err(PortError(format!("watch {id} stopped: {reason}")));
            }
            if let Some(snapshot) = &state.snapshot {
                return Ok(snapshot.clone());
            }
            state = waited(&shared.settled, state);
        }
    }

    fn settled(&self, id: &str) -> Result<Arc<Built>, PortError> {
        let shared = self.shared_of(id)?;
        let snapshot = locked(&shared.state).snapshot.clone();
        if let Some(Liveness::Gone { reason }) = snapshot.map(|snapshot| snapshot.liveness()) {
            self.inner.forget(id);
            return Err(PortError(format!("watch {id} stopped: {reason}")));
        }
        let mut state = locked(&shared.state);
        let target = state.requested;
        loop {
            if let Some(reason) = &state.ended {
                return Err(PortError(format!("watch {id} stopped: {reason}")));
            }
            if state.answered >= target {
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
        let shared = self.shared_of(id)?;
        let latest = locked(&shared.state).outcome.clone();
        match latest {
            Some(Ok(built)) => Ok(built),
            Some(Err(error)) => Err(PortError(error)),
            None => Err(PortError(format!("watch {id} has no graph yet"))),
        }
    }

    pub fn read_changes(&self, id: &str) -> Result<String, PortError> {
        Ok(self.settled(id)?.json.clone())
    }

    pub fn diff(&self, id: &str, file: &str) -> Result<String, PortError> {
        let repo = self.snapshot(id)?;
        let mut diff = repo.file_diff(file, REVIEW_CONTEXT_LINES)?;
        let tokens_of = |lines: Option<Vec<String>>| {
            lines
                .map(|lines| self.inner.ports.highlighter.tokens(file, &lines.join("\n")))
                .unwrap_or_default()
        };
        paint(
            &mut diff,
            &tokens_of(repo.older_lines(file)?),
            &tokens_of(repo.newer_lines(file)?),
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
        let repo = self.snapshot(id)?;
        let mut reading = locked(&languages);
        read_in(&self.inner, repo.as_ref(), &mut reading)?;
        let language = reading
            .languages
            .iter_mut()
            .find(|language| language.owns(file))
            .ok_or_else(|| PortError(format!("no language server reads {file}")))?;
        let places = language.places(file, line, column)?;
        serde_json::to_string(&places).map_err(|error| PortError(error.to_string()))
    }

    pub fn file(&self, id: &str, file: &str) -> Result<String, PortError> {
        let (record, _) = self.record_of(id)?;
        let repo = self.snapshot(id)?;
        if !inside(Path::new(&record.folder), file) {
            return Err(PortError(format!(
                "{file} is not a file in the watched folder"
            )));
        }
        let lines = repo
            .newer_lines(file)?
            .ok_or_else(|| PortError(format!("{file} could not be read as text")))?;
        let tokens = self.inner.ports.highlighter.tokens(file, &lines.join("\n"));
        serde_json::to_string(&serde_json::json!({ "lines": lines, "tokens": tokens }))
            .map_err(|error| PortError(error.to_string()))
    }

    fn history_for(&self, folder: &str) -> Result<Arc<History>, PortError> {
        let path = Path::new(folder);
        let signature = self.inner.ports.histories.signature(path)?;
        if let Some(history) = locked(&self.inner.histories).get(folder)
            && history.signature == signature
        {
            return Ok(history.clone());
        }
        let history = Arc::new(history_of(
            signature,
            self.inner.ports.histories.logged(path)?,
        ));
        locked(&self.inner.histories).insert(folder.to_string(), history.clone());
        Ok(history)
    }

    pub fn history(&self, id: &str, from: usize, count: usize) -> Result<String, PortError> {
        let (record, _) = self.record_of(id)?;
        let history = self.history_for(&record.folder)?;
        let from = from.min(history.commits.len());
        let until = from.saturating_add(count).min(history.commits.len());
        serde_json::to_string(&HistoryPage {
            total: history.commits.len(),
            lanes: history.lanes,
            head: history.logged.head.as_deref(),
            branch: history.logged.branch.as_deref(),
            upstream: history.logged.upstream.as_deref(),
            own_commits: history.own,
            commits: &history.commits[from..until],
        })
        .map_err(|error| PortError(error.to_string()))
    }

    pub fn marks(&self, id: &str) -> Result<String, PortError> {
        let marks = self.snapshot(id)?.marks()?;
        serde_json::to_string(&marks).map_err(|error| PortError(error.to_string()))
    }

    pub fn change_map(&self, id: &str, changed_only: bool) -> Result<String, PortError> {
        let built = self.latest(id)?;
        let change_map = &built.change_set.change_map;
        let shown = if changed_only {
            change_map.changed_only()
        } else {
            change_map.clone()
        };
        if shown.boxes.is_empty() {
            return Ok(String::new());
        }
        Ok(draw::change_map(&shown, Fonts::Named).svg)
    }

    pub fn set_streamed(&self, id: &str, streamed: bool) {
        if locked(&self.inner.watches).contains_key(id) {
            self.inner
                .streamed_flag(id)
                .store(streamed, Ordering::Relaxed);
        }
    }

    pub fn shown_tab(&self, id: &str) -> Option<Shown> {
        locked(&self.inner.watches).get(id).map(shown_of)
    }

    pub fn shown(&self) -> Vec<Shown> {
        let mut shown: Vec<Shown> = locked(&self.inner.watches).values().map(shown_of).collect();
        shown.sort_by_key(|watch| watch.id.parse::<u64>().unwrap_or(u64::MAX));
        shown
    }
}
