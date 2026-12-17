use indexmap::{IndexMap, IndexSet};

use crate::diff::{FileChange, FileKind, MoveSyntax, moved_in};
use crate::ports::{Call, Function, Language, PortError, Repo};
use crate::sequences::{
    ChangedFile, EdgeStyle, Event, Lifeline, Overview, OverviewBox, OverviewEdge, OverviewRow,
    Sequence, Sequences, Status,
};

struct Touched {
    function: Function,
    status: Status,
    language: usize,
}

struct Reading<'a> {
    languages: &'a mut [Box<dyn Language>],
    changes: IndexMap<String, FileChange>,
    moved: IndexSet<(String, u32)>,
    touched: IndexMap<(String, u32), Touched>,
    calls: IndexMap<(String, u32), Vec<Call>>,
    not_read: IndexMap<String, String>,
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
        repo.baseline_lines(&change.path)?,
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

fn held_label_of(function: &Function) -> String {
    match &function.container {
        Some(container) => label_of(&Function {
            name: format!("{container}.{}", function.name),
            ..function.clone()
        }),
        None => label_of(function),
    }
}

fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(folder, _)| folder)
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

impl Reading<'_> {
    fn read_touched(&mut self) {
        let paths: Vec<String> = self.changes.keys().cloned().collect();
        for path in paths {
            let change = &self.changes[&path];
            if change.kind == FileKind::Deleted {
                continue;
            }
            let Some(language) = language_of(self.languages, &path) else {
                continue;
            };
            let functions = match self.languages[language].functions(&path) {
                Ok(functions) => functions,
                Err(refusal) => {
                    self.not_read.insert(path, refusal.0);
                    continue;
                }
            };
            let change = &self.changes[&path];
            for function in functions {
                if !change.touches(function.first_line, function.last_line) {
                    continue;
                }
                let status = if change.kind == FileKind::Added
                    || change.added_all(function.first_line, function.last_line)
                {
                    Status::New
                } else {
                    Status::Changed
                };
                self.touched.insert(
                    key_of(&function),
                    Touched {
                        function,
                        status,
                        language,
                    },
                );
            }
        }
    }

    fn read_calls(&mut self) {
        let keys: Vec<(String, u32)> = self.touched.keys().cloned().collect();
        for key in keys {
            let touched = &self.touched[&key];
            let language = touched.language;
            let function = touched.function.clone();
            if self.not_read.contains_key(&function.path) {
                continue;
            }
            match self.languages[language].calls(&function) {
                Ok(found) => {
                    let mut calls: Vec<Call> = found
                        .into_iter()
                        .filter(|call| !call.target.path.starts_with('/'))
                        .collect();
                    calls.sort_by_key(|call| (call.line, call.column));
                    self.calls.insert(key, calls);
                }
                Err(refusal) => {
                    self.not_read.insert(function.path.clone(), refusal.0);
                }
            }
        }
        let not_read = &self.not_read;
        self.touched
            .retain(|(path, _), _| !not_read.contains_key(path));
        self.calls
            .retain(|(path, _), _| !not_read.contains_key(path));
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
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Grouping {
    Holder,
    Folder,
}

struct Drawing {
    grouping: Grouping,
    lifelines: IndexMap<String, (Lifeline, Vec<Status>, String)>,
    events: Vec<Event>,
    reached: IndexSet<(String, u32)>,
    files: IndexSet<String>,
}

impl Drawing {
    fn new(grouping: Grouping) -> Drawing {
        Drawing {
            grouping,
            lifelines: IndexMap::new(),
            events: Vec::new(),
            reached: IndexSet::new(),
            files: IndexSet::new(),
        }
    }

    fn lifeline(&mut self, function: &Function, status: Status) -> String {
        self.files.insert(function.path.clone());
        let (holder, subtitle) = match self.grouping {
            Grouping::Folder => (folder_of(&function.path).to_string(), String::new()),
            Grouping::Holder => {
                let file = function.path.rsplit('/').next().unwrap_or(&function.path);
                let subtitle = match &function.container {
                    Some(container) if !file.starts_with(container.as_str()) => file.to_string(),
                    _ => String::new(),
                };
                (function.holder(), subtitle)
            }
        };
        let id = slug(&holder);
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

    fn label(&self, function: &Function) -> String {
        match self.grouping {
            Grouping::Holder => label_of(function),
            Grouping::Folder => held_label_of(function),
        }
    }

    fn found(&mut self, reading: &Reading<'_>, function: &Function) {
        let status = reading.function_status(function);
        let to = self.lifeline(function, status);
        self.events.push(Event::Found {
            to,
            label: self.label(function),
            refs: vec![format!("{}:{}", function.path, function.name_line)],
            status,
        });
    }

    fn walk(&mut self, reading: &Reading<'_>, function: &Function) {
        let key = key_of(function);
        self.reached.insert(key.clone());
        let from = self.lifeline(function, reading.function_status(function));
        for call in reading.calls.get(&key).into_iter().flatten() {
            let status = reading.call_status(function, call);
            let target_touched = reading.touched.contains_key(&key_of(&call.target));
            if self.grouping == Grouping::Folder && status == Status::Same && !target_touched {
                continue;
            }
            let to = self.lifeline(&call.target, reading.function_status(&call.target));
            let refs = vec![format!("{}:{}", function.path, call.line)];
            let label = self.label(&call.target);
            if from == to {
                self.events.push(Event::SelfCall {
                    on: from.clone(),
                    label,
                    refs,
                    status,
                    key: false,
                });
            } else {
                self.events.push(Event::Call {
                    from: from.clone(),
                    to: to.clone(),
                    label,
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

    fn callers_first(&self) -> Vec<&String> {
        let mut callers: IndexMap<&String, IndexSet<&String>> = self
            .lifelines
            .keys()
            .map(|id| (id, IndexSet::new()))
            .collect();
        for event in &self.events {
            if let Event::Call { from, to, .. } = event
                && from != to
                && let Some(waiting) = callers.get_mut(to)
            {
                waiting.insert(from);
            }
        }
        let title = |id: &String| self.lifelines[id].0.title.clone();
        let mut placed: Vec<&String> = Vec::new();
        while placed.len() < callers.len() {
            let next = callers
                .iter()
                .filter(|(id, _)| !placed.contains(id))
                .min_by_key(|(id, from)| {
                    let unplaced_callers = from
                        .iter()
                        .filter(|caller| !placed.contains(caller))
                        .count();
                    (unplaced_callers, title(id))
                })
                .map(|(id, _)| *id);
            placed.extend(next);
        }
        placed
    }

    fn finished_lifelines(&self) -> Vec<Lifeline> {
        let order: Vec<&String> = match self.grouping {
            Grouping::Holder => self.lifelines.keys().collect(),
            Grouping::Folder => self.callers_first(),
        };
        order
            .into_iter()
            .map(|id| &self.lifelines[id])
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

pub fn build(
    repo: &dyn Repo,
    baseline: &str,
    languages: &mut [Box<dyn Language>],
) -> Result<Sequences, PortError> {
    let changes: IndexMap<String, FileChange> = repo
        .changes()?
        .into_iter()
        .map(|change| (change.path.clone(), change))
        .collect();
    let files: Vec<ChangedFile> = changes
        .values()
        .map(|change| ChangedFile {
            path: change.path.clone(),
            status: file_status(change.kind),
            added: change.added.len(),
            removed: change.removed.len(),
            language: language_of(languages, &change.path)
                .map(|index| languages[index].name().to_string()),
            not_read: None,
        })
        .collect();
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
    };
    reading.read_touched();
    reading.read_calls();
    let files: Vec<ChangedFile> = files
        .into_iter()
        .map(|file| ChangedFile {
            not_read: reading.not_read.get(&file.path).cloned(),
            ..file
        })
        .collect();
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
    let mut map = Drawing::new(Grouping::Folder);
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
        let mut drawing = Drawing::new(Grouping::Holder);
        drawing.walk(&reading, &function);
        map.found(&reading, &function);
        map.walk(&reading, &function);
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
    let map = Sequence {
        id: "map".to_string(),
        name: "Change map".to_string(),
        entry: String::new(),
        added: false,
        lifelines: map.finished_lifelines(),
        events: map.events,
        files: map.files.into_iter().collect(),
    };
    Ok(Sequences {
        baseline: baseline.to_string(),
        files,
        sequences,
        map,
        overview: Overview {
            rows,
            links: Vec::new(),
        },
    })
}

fn key_of_call(call: &Call) -> (String, u32) {
    key_of(&call.target)
}
