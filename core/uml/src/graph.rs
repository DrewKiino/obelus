use std::collections::HashMap;

use indexmap::{IndexMap, IndexSet};

use crate::ports::{Call, Function, Language, PortError, Repo};
use crate::sequences::{
    ChangeSet, ChangedFile, Component, Components, EdgeStyle, Event, Lifeline, Overview,
    OverviewBox, OverviewEdge, OverviewRow, Sequence, Sequences, Status, Uses,
};
use diff::{FileChange, FileKind, MoveSyntax, moved_in};

struct Touched {
    function: Function,
    status: Status,
}

struct Reading<'a> {
    languages: &'a mut [Box<dyn Language>],
    changes: IndexMap<String, FileChange>,
    moved: IndexSet<(String, u32)>,
    touched: IndexMap<(String, u32), Touched>,
    calls: IndexMap<(String, u32), Vec<Call>>,
    not_read: IndexMap<String, String>,
    read_paths: IndexSet<String>,
}

fn language_of(languages: &[Box<dyn Language>], path: &str) -> Option<usize> {
    languages.iter().position(|language| language.owns(path))
}

fn file_status(kind: FileKind) -> Status {
    match kind {
        FileKind::Added => Status::New,
        FileKind::Modified => Status::Changed,
        FileKind::Deleted => Status::Removed,
    }
}

fn moved_lines(repo: &dyn Repo, change: &FileChange) -> Result<Vec<(String, u32)>, PortError> {
    let Some(syntax) = MoveSyntax::of(&change.path) else {
        return Ok(Vec::new());
    };
    if change.kind != FileKind::Modified {
        return Ok(Vec::new());
    }
    let (Some(before), Some(after)) = (
        repo.older_lines(&change.path)?,
        repo.folder_lines(&change.path)?,
    ) else {
        return Ok(Vec::new());
    };
    let mut lines = Vec::new();
    for moved in moved_in(&change.path, &before, &after, syntax) {
        let range = moved.reference.rsplit(':').next().unwrap_or_default();
        let (first, last) = range.split_once('-').unwrap_or((range, range));
        let (Ok(first), Ok(last)) = (first.parse::<u32>(), last.parse::<u32>()) else {
            continue;
        };
        lines.extend((first..=last).map(|line| (change.path.clone(), line)));
    }
    Ok(lines)
}

fn key_of(function: &Function) -> (String, u32) {
    (function.path.clone(), function.name_line)
}

fn label_of(function: &Function) -> String {
    if function.name.contains('(') {
        format!("`{}`", function.name)
    } else {
        format!("`{}()`", function.name)
    }
}

fn folder_of(path: &str) -> String {
    path.rsplit_once('/')
        .map_or(path, |(folder, _)| folder)
        .to_string()
}

fn combined(statuses: &[Status]) -> Status {
    if statuses.is_empty() || statuses.iter().all(|status| *status == Status::Same) {
        Status::Same
    } else if statuses.iter().all(|status| *status == Status::New) {
        Status::New
    } else {
        Status::Changed
    }
}

fn slug(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

type FunctionKey = (String, u32);

#[derive(Default)]
struct LanguageReading {
    touched: IndexMap<String, Vec<(FunctionKey, Touched)>>,
    calls: IndexMap<(String, u32), Vec<Call>>,
    not_read: IndexMap<String, String>,
}

fn touched_in(change: &FileChange, functions: Vec<Function>) -> Vec<(FunctionKey, Touched)> {
    functions
        .into_iter()
        .filter(|function| change.touches(function.first_line, function.last_line))
        .map(|function| {
            let status = if change.kind == FileKind::Added
                || change.added_all(function.first_line, function.last_line)
            {
                Status::New
            } else {
                Status::Changed
            };
            (key_of(&function), Touched { function, status })
        })
        .collect()
}

fn read_language(
    language: &mut dyn Language,
    changes: &IndexMap<String, FileChange>,
    paths: Vec<&String>,
) -> LanguageReading {
    let mut read = LanguageReading::default();
    for path in paths {
        match language.functions(path) {
            Ok(functions) => {
                read.touched
                    .insert(path.clone(), touched_in(&changes[path], functions));
            }
            Err(refusal) => {
                read.not_read.insert(path.clone(), refusal.0);
            }
        }
    }
    for (path, touched) in &read.touched {
        for (key, touched) in touched {
            if read.not_read.contains_key(path) {
                break;
            }
            match language.calls(&touched.function) {
                Ok(found) => {
                    let mut calls: Vec<Call> = found
                        .into_iter()
                        .filter(|call| !call.target.path.starts_with('/'))
                        .collect();
                    calls.sort_by_key(|call| (call.line, call.column));
                    read.calls.insert(key.clone(), calls);
                }
                Err(refusal) => {
                    read.not_read.insert(path.clone(), refusal.0);
                }
            }
        }
    }
    read
}

impl Reading<'_> {
    fn read_languages(&mut self) {
        let changes = &self.changes;
        let mut paths_of: Vec<Vec<&String>> = vec![Vec::new(); self.languages.len()];
        for (path, change) in changes {
            if change.kind == FileKind::Deleted {
                continue;
            }
            if let Some(index) = language_of(self.languages, path)
                && !self.languages[index].is_test(path)
            {
                paths_of[index].push(path);
                self.read_paths.insert(path.clone());
            }
        }
        let reads: Vec<LanguageReading> = std::thread::scope(|scope| {
            let running: Vec<_> = self
                .languages
                .iter_mut()
                .zip(paths_of)
                .filter(|(_, paths)| !paths.is_empty())
                .map(|(language, paths)| {
                    scope.spawn(move || read_language(language.as_mut(), changes, paths))
                })
                .collect();
            running
                .into_iter()
                .map(|reading| {
                    reading
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
                })
                .collect()
        });
        let mut touched = IndexMap::new();
        let mut calls = IndexMap::new();
        let mut not_read = IndexMap::new();
        for read in reads {
            touched.extend(read.touched);
            calls.extend(read.calls);
            not_read.extend(read.not_read);
        }
        for path in self.changes.keys() {
            if let Some(reason) = not_read.shift_remove(path) {
                self.not_read.insert(path.clone(), reason);
                continue;
            }
            for (key, function) in touched.shift_remove(path).unwrap_or_default() {
                if let Some(found) = calls.shift_remove(&key) {
                    self.calls.insert(key.clone(), found);
                }
                self.touched.insert(key, function);
            }
        }
    }

    fn call_status(&self, caller: &Function, call: &Call) -> Status {
        if self.moved.contains(&(caller.path.clone(), call.line)) {
            return Status::Moved;
        }
        let Some(change) = self.changes.get(&caller.path) else {
            return Status::Same;
        };
        if change.kind == FileKind::Added {
            return Status::New;
        }
        if change.added.binary_search(&call.line).is_err() {
            return Status::Same;
        }
        if change.replacing.binary_search(&call.line).is_ok() {
            Status::Changed
        } else {
            Status::New
        }
    }

    fn function_status(&self, function: &Function) -> Status {
        self.touched
            .get(&key_of(function))
            .map_or(Status::Same, |touched| touched.status)
    }

    fn components(&self) -> Components {
        let mut folders: IndexMap<String, Vec<Status>> = IndexMap::new();
        for touched in self.touched.values() {
            folders
                .entry(folder_of(&touched.function.path))
                .or_default()
                .push(touched.status);
        }
        let mut uses: IndexMap<(String, String), Vec<Status>> = IndexMap::new();
        for (key, calls) in &self.calls {
            let caller = &self.touched[key].function;
            let from = folder_of(&caller.path);
            for call in calls {
                let to = folder_of(&call.target.path);
                if to == from {
                    continue;
                }
                folders.entry(to.clone()).or_default();
                uses.entry((from.clone(), to))
                    .or_default()
                    .push(self.call_status(caller, call));
            }
        }
        folders.sort_keys();
        uses.sort_keys();
        let mut tallies: HashMap<String, (usize, usize)> = HashMap::new();
        for path in &self.read_paths {
            let change = &self.changes[path];
            let tally = tallies.entry(folder_of(path)).or_default();
            tally.0 += change.added.len();
            tally.1 += change.removed.len();
        }
        Components {
            boxes: folders
                .into_iter()
                .map(|(folder, statuses)| {
                    let (added, removed) = tallies.get(&folder).copied().unwrap_or_default();
                    (folder, statuses, added, removed)
                })
                .map(|(folder, statuses, added, removed)| Component {
                    lines: added + removed,
                    added,
                    removed,
                    folder,
                    status: combined(&statuses),
                    changed: statuses.len(),
                })
                .collect(),
            uses: uses
                .into_iter()
                .map(|((from, to), statuses)| Uses {
                    from,
                    to,
                    status: combined(&statuses),
                    calls: statuses.len(),
                })
                .collect(),
        }
    }
}

struct Drawing {
    lifelines: IndexMap<String, (Lifeline, Vec<Status>, String)>,
    events: Vec<Event>,
    reached: IndexSet<(String, u32)>,
    files: IndexSet<String>,
}

impl Drawing {
    fn lifeline(&mut self, function: &Function, status: Status) -> String {
        let holder = function.holder();
        let id = slug(&holder);
        self.files.insert(function.path.clone());
        let file = function.path.rsplit('/').next().unwrap_or(&function.path);
        let subtitle = match &function.container {
            Some(container) if !file.starts_with(container.as_str()) => file.to_string(),
            _ => String::new(),
        };
        let entry = self.lifelines.entry(id.clone()).or_insert_with(|| {
            (
                Lifeline {
                    id: id.clone(),
                    title: holder,
                    subtitle,
                    status: Status::Same,
                },
                Vec::new(),
                function.name.clone(),
            )
        });
        entry.1.push(status);
        id
    }

    fn walk(&mut self, reading: &Reading<'_>, function: &Function) {
        let key = key_of(function);
        self.reached.insert(key.clone());
        let from = self.lifeline(function, reading.function_status(function));
        for call in reading.calls.get(&key).into_iter().flatten() {
            let status = reading.call_status(function, call);
            let to = self.lifeline(&call.target, reading.function_status(&call.target));
            let refs = vec![format!("{}:{}", function.path, call.line)];
            if from == to {
                self.events.push(Event::SelfCall {
                    on: from.clone(),
                    label: label_of(&call.target),
                    refs,
                    status,
                    key: false,
                });
            } else {
                self.events.push(Event::Call {
                    from: from.clone(),
                    to: to.clone(),
                    label: label_of(&call.target),
                    refs,
                    status,
                    key: false,
                    via: None,
                });
            }
            let target = key_of(&call.target);
            if reading.touched.contains_key(&target) && !self.reached.contains(&target) {
                let target_function = reading.touched[&target].function.clone();
                self.walk(reading, &target_function);
            }
        }
    }

    fn finished_lifelines(&self) -> Vec<Lifeline> {
        self.lifelines
            .values()
            .map(|(lifeline, statuses, _)| {
                let status = if !statuses.is_empty() && statuses.iter().all(|s| *s == Status::New) {
                    Status::New
                } else if statuses
                    .iter()
                    .any(|s| matches!(s, Status::New | Status::Changed | Status::Moved))
                {
                    Status::Changed
                } else {
                    Status::Same
                };
                Lifeline {
                    status,
                    ..lifeline.clone()
                }
            })
            .collect()
    }

    fn overview_row(&self, sequence: &Sequence) -> OverviewRow {
        let boxes = sequence
            .lifelines
            .iter()
            .enumerate()
            .map(|(slot, lifeline)| OverviewBox {
                id: lifeline.id.clone(),
                title: lifeline.title.clone(),
                subtitle: format!(".{}", self.lifelines[&lifeline.id].2),
                status: lifeline.status,
                key: false,
                slot: Some(slot),
            })
            .collect();
        let mut seen: IndexSet<(String, String)> = IndexSet::new();
        let mut edges = Vec::new();
        for event in &sequence.events {
            if let Event::Call {
                from, to, label, ..
            } = event
                && seen.insert((from.clone(), to.clone()))
            {
                edges.push(OverviewEdge {
                    from: from.clone(),
                    to: to.clone(),
                    label: label.clone(),
                    style: EdgeStyle::Plain,
                });
            }
        }
        OverviewRow {
            sequence: sequence.id.clone(),
            label: format!("At `{}`", sequence.name),
            boxes,
            edges,
        }
    }
}

pub struct Listed {
    changes: IndexMap<String, FileChange>,
    pub files: Vec<ChangedFile>,
}

pub fn listed(repo: &dyn Repo) -> Result<Listed, PortError> {
    let changes: IndexMap<String, FileChange> = repo
        .changes()?
        .into_iter()
        .map(|change| (change.path.clone(), change))
        .collect();
    let files = changes
        .values()
        .map(|change| ChangedFile {
            path: change.path.clone(),
            status: file_status(change.kind),
            added: change.added.len(),
            removed: change.removed.len(),
            language: None,
            not_read: None,
            untracked: change.untracked,
        })
        .collect();
    Ok(Listed { changes, files })
}

fn read<'a>(
    repo: &dyn Repo,
    languages: &'a mut [Box<dyn Language>],
    listed: Listed,
) -> Result<(Reading<'a>, Vec<ChangedFile>), PortError> {
    let Listed { changes, files } = listed;
    let mut moved = IndexSet::new();
    for change in changes.values() {
        moved.extend(moved_lines(repo, change)?);
    }
    let mut reading = Reading {
        languages,
        changes,
        moved,
        touched: IndexMap::new(),
        calls: IndexMap::new(),
        not_read: IndexMap::new(),
        read_paths: IndexSet::new(),
    };
    reading.read_languages();
    let files: Vec<ChangedFile> = files
        .into_iter()
        .map(|file| ChangedFile {
            language: language_of(reading.languages, &file.path)
                .map(|index| reading.languages[index].name().to_string()),
            not_read: reading.not_read.get(&file.path).cloned(),
            ..file
        })
        .collect();
    Ok((reading, files))
}

pub fn change_set(
    repo: &dyn Repo,
    languages: &mut [Box<dyn Language>],
    listed: Listed,
) -> Result<ChangeSet, PortError> {
    let (reading, files) = read(repo, languages, listed)?;
    Ok(ChangeSet {
        compared: repo.compared()?,
        files,
        change_map: reading.components(),
    })
}

pub fn build(repo: &dyn Repo, languages: &mut [Box<dyn Language>]) -> Result<Sequences, PortError> {
    let (reading, files) = read(repo, languages, listed(repo)?)?;
    let called: IndexSet<(String, u32)> = reading
        .calls
        .iter()
        .flat_map(|(caller, calls)| {
            calls
                .iter()
                .map(key_of_call)
                .filter(move |target| target != caller)
        })
        .filter(|target| reading.touched.contains_key(target))
        .collect();
    let mut entries: Vec<(String, u32)> = reading
        .touched
        .keys()
        .filter(|key| !called.contains(*key))
        .cloned()
        .collect();
    let mut covered: IndexSet<(String, u32)> = IndexSet::new();
    let mut sequences = Vec::new();
    let mut rows = Vec::new();
    let mut next = 0;
    loop {
        let entry = if next < entries.len() {
            entries[next].clone()
        } else if let Some(left) = reading.touched.keys().find(|key| !covered.contains(*key)) {
            entries.push(left.clone());
            left.clone()
        } else {
            break;
        };
        next += 1;
        if covered.contains(&entry) {
            continue;
        }
        let touched = &reading.touched[&entry];
        let function = touched.function.clone();
        let mut drawing = Drawing {
            lifelines: IndexMap::new(),
            events: Vec::new(),
            reached: IndexSet::new(),
            files: IndexSet::new(),
        };
        drawing.walk(&reading, &function);
        covered.extend(drawing.reached.iter().cloned());
        let sequence = Sequence {
            id: format!("s{}", sequences.len() + 1),
            name: format!("{}.{}", function.holder(), function.name),
            entry: format!("{}:{}", function.path, function.name_line),
            added: touched.status == Status::New,
            lifelines: drawing.finished_lifelines(),
            events: drawing.events.clone(),
            files: drawing.files.iter().cloned().collect(),
        };
        rows.push(drawing.overview_row(&sequence));
        sequences.push(sequence);
    }
    Ok(Sequences {
        compared: repo.compared()?,
        files,
        components: reading.components(),
        sequences,
        overview: Overview {
            rows,
            links: Vec::new(),
        },
    })
}

fn key_of_call(call: &Call) -> (String, u32) {
    key_of(&call.target)
}
