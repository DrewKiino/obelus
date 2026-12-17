use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use diff_core::PortError;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use super::{fingerprint, written};

const RECORD_FILE: &str = "indexed.json";

#[derive(Default, Serialize, Deserialize)]
struct Record {
    arguments: String,
    files: IndexMap<PathBuf, Indexed>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Indexed {
    stamp: String,
    failed: Option<String>,
}

pub struct Folders {
    pub store: PathBuf,
    pub units: PathBuf,
    pub record: PathBuf,
}

impl Folders {
    pub fn in_folder(folder: &Path) -> Folders {
        Folders {
            store: folder.join("index"),
            units: folder.join("units"),
            record: folder.join(RECORD_FILE),
        }
    }
}

pub struct Refreshed {
    pub changed: bool,
    pub failed: IndexMap<PathBuf, String>,
}

fn stamp(path: &Path) -> String {
    std::fs::metadata(path)
        .map(|metadata| {
            let modified = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|since| since.as_nanos())
                .unwrap_or_default();
            format!("{modified}:{}", metadata.len())
        })
        .unwrap_or_default()
}

fn first_error(output: &[u8]) -> String {
    let printed = String::from_utf8_lossy(output);
    printed
        .lines()
        .find(|line| line.contains("error:"))
        .map(|line| {
            line.split("error:")
                .last()
                .unwrap_or(line)
                .trim()
                .to_string()
        })
        .unwrap_or_else(|| "the compiler stopped without naming an error".to_string())
}

fn index_one(arguments: &[String], file: &Path, folders: &Folders) -> Option<String> {
    let unit = folders
        .units
        .join(format!("{}.o", fingerprint(&[&file.to_string_lossy()])));
    let (program, rest) = arguments.split_first()?;
    let output = Command::new(program)
        .args(rest)
        .arg("-index-file")
        .arg("-index-file-path")
        .arg(file)
        .arg("-index-unit-output-path")
        .arg(&unit)
        .arg("-o")
        .arg(&unit)
        .arg("-index-store-path")
        .arg(&folders.store)
        .output();
    match output {
        Ok(output) if output.status.success() => None,
        Ok(output) => Some(first_error(&output.stderr)),
        Err(error) => Some(format!("{program} could not start: {error}")),
    }
}

fn index_all(
    arguments: &[String],
    files: Vec<PathBuf>,
    folders: &Folders,
) -> Vec<(PathBuf, Indexed)> {
    let workers = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .min(files.len().max(1));
    let queue = Mutex::new(files);
    let done = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(file) = queue.lock().ok().and_then(|mut queue| queue.pop()) {
                    let before = stamp(&file);
                    let failed = index_one(arguments, &file, folders);
                    if let Ok(mut done) = done.lock() {
                        done.push((
                            file,
                            Indexed {
                                stamp: before,
                                failed,
                            },
                        ));
                    }
                }
            });
        }
    });
    done.into_inner().unwrap_or_default()
}

pub fn refresh(
    arguments: &[String],
    generated: &str,
    sources: &[PathBuf],
    folders: &Folders,
) -> Result<Refreshed, PortError> {
    let arguments_key = fingerprint(&[&arguments.join("\n"), generated]);
    let mut record: Record = std::fs::read_to_string(&folders.record)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let lost_a_file = record.files.keys().any(|file| !sources.contains(file));
    let wiped = record.arguments != arguments_key || lost_a_file;
    if wiped {
        for folder in [&folders.store, &folders.units] {
            if folder.exists() {
                std::fs::remove_dir_all(folder)
                    .map_err(|error| PortError(format!("{}: {error}", folder.display())))?;
            }
        }
        record = Record {
            arguments: arguments_key,
            files: IndexMap::new(),
        };
    }
    std::fs::create_dir_all(&folders.units)
        .map_err(|error| PortError(format!("{}: {error}", folders.units.display())))?;
    let stale: Vec<PathBuf> = sources
        .iter()
        .filter(|file| {
            record
                .files
                .get(*file)
                .is_none_or(|indexed| indexed.stamp != stamp(file))
        })
        .cloned()
        .collect();
    let changed = wiped || !stale.is_empty();
    for (file, indexed) in index_all(arguments, stale, folders) {
        record.files.insert(file, indexed);
    }
    if changed {
        written(
            &folders.record,
            &serde_json::to_string(&record).map_err(|error| PortError(error.to_string()))?,
        )?;
    }
    Ok(Refreshed {
        changed,
        failed: record
            .files
            .iter()
            .filter_map(|(file, indexed)| Some((file.clone(), indexed.failed.clone()?)))
            .collect(),
    })
}
