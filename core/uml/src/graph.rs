use indexmap::{IndexMap, IndexSet};

use crate::components::{ChangeSet, ChangedFile, Component, Components, Status, Uses};
use crate::ports::{Call, Function, Language, PortError, Repo};
use diff::{FileChange, FileKind, MoveSyntax, moved_in};

type FunctionKey = (String, u32);

struct Touched {
    function: Function,
    status: Status,
}

struct Reading {
    changes: IndexMap<String, FileChange>,
    moved: IndexSet<(String, u32)>,
    touched: IndexMap<FunctionKey, Touched>,
    calls: IndexMap<FunctionKey, Vec<Call>>,
    language_of: IndexMap<String, &'static str>,
    not_read: IndexMap<String, String>,
    counted: IndexSet<String>,
}

#[derive(Default)]
struct LanguageReading {
    touched: IndexMap<String, Vec<(FunctionKey, Touched)>>,
    calls: IndexMap<FunctionKey, Vec<Call>>,
    not_read: IndexMap<String, String>,
}

#[derive(Default)]
struct Tally {
    functions: Vec<Status>,
    files: Vec<Status>,
    added: usize,
    removed: usize,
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
        repo.newer_lines(&change.path)?,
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

fn key_of(function: &Function) -> FunctionKey {
    (function.path.clone(), function.name_line)
}

fn folder_of(path: &str) -> String {
    path.rsplit_once('/')
        .map_or(path, |(folder, _)| folder)
        .to_string()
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

fn read_language<L: Language + ?Sized>(
    language: &mut L,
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

impl Reading {
    fn read_languages<L: Language + ?Sized>(&mut self, languages: &mut [Box<L>]) {
        let changes = &self.changes;
        let mut paths_of: Vec<Vec<&String>> = vec![Vec::new(); languages.len()];
        for (path, change) in changes {
            let Some(index) = languages.iter().position(|language| language.owns(path)) else {
                continue;
            };
            self.language_of
                .insert(path.clone(), languages[index].name());
            if languages[index].is_test(path) {
                continue;
            }
            self.counted.insert(path.clone());
            if change.kind != FileKind::Deleted {
                paths_of[index].push(path);
            }
        }
        let reads: Vec<LanguageReading> = std::thread::scope(|scope| {
            let running: Vec<_> = languages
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

    fn components(&self) -> Components {
        let mut folders: IndexMap<String, Tally> = IndexMap::new();
        for path in &self.counted {
            let change = &self.changes[path];
            let tally = folders.entry(folder_of(path)).or_default();
            tally.files.push(file_status(change.kind));
            tally.added += change.added.len();
            tally.removed += change.removed.len();
        }
        for touched in self.touched.values() {
            folders
                .entry(folder_of(&touched.function.path))
                .or_default()
                .functions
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
        Components {
            boxes: folders
                .into_iter()
                .map(|(folder, tally)| Component {
                    folder,
                    status: tally.status(),
                    changed: tally.functions.len(),
                    lines: tally.added + tally.removed,
                    added: tally.added,
                    removed: tally.removed,
                })
                .collect(),
            uses: uses
                .into_iter()
                .map(|((from, to), statuses)| Uses {
                    from,
                    to,
                    status: Status::combined(&statuses),
                    calls: statuses.len(),
                })
                .collect(),
        }
    }
}

impl Tally {
    fn status(&self) -> Status {
        let only_adds_functions =
            self.removed == 0 && Status::combined(&self.functions) == Status::New;
        match Status::combined(&self.files) {
            Status::Changed if only_adds_functions => Status::New,
            files => files,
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
            renamed_from: change.renamed_from.clone(),
            untracked: change.untracked,
        })
        .collect();
    Ok(Listed { changes, files })
}

pub fn change_set<L: Language + ?Sized>(
    repo: &dyn Repo,
    languages: &mut [Box<L>],
    listed: Listed,
) -> Result<ChangeSet, PortError> {
    let Listed { changes, files } = listed;
    let mut moved = IndexSet::new();
    for change in changes.values() {
        moved.extend(moved_lines(repo, change)?);
    }
    let mut reading = Reading {
        changes,
        moved,
        touched: IndexMap::new(),
        calls: IndexMap::new(),
        language_of: IndexMap::new(),
        not_read: IndexMap::new(),
        counted: IndexSet::new(),
    };
    reading.read_languages(languages);
    let files = files
        .into_iter()
        .map(|file| ChangedFile {
            language: reading
                .language_of
                .get(&file.path)
                .map(|name| (*name).to_string()),
            not_read: reading.not_read.get(&file.path).cloned(),
            ..file
        })
        .collect();
    Ok(ChangeSet {
        compared: repo.compared()?,
        files,
        change_map: reading.components(),
    })
}
