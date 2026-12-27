use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use uml::PortError;

use super::{fingerprint, shell_words, written};

const RECORD_FILE: &str = "indexed.json";
const SOURCE_ENDING: &str = ".swift";
const SOURCES_FILE: &str = "sources.txt";
const UNITS_FILE: &str = "units.txt";
const FASTER_IN_ONE_PASS: usize = 40;
const TYPE_CHECK_FAILED: i32 = 1;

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

fn first_error_of_each_file(output: &[u8]) -> IndexMap<PathBuf, String> {
    let printed = String::from_utf8_lossy(output);
    let mut errors = IndexMap::new();
    for line in printed.lines() {
        let Some((place, reason)) = line.split_once(": error: ") else {
            continue;
        };
        let file = place.rsplitn(3, ':').last().unwrap_or(place);
        if file.ends_with(SOURCE_ENDING) {
            errors
                .entry(PathBuf::from(file))
                .or_insert_with(|| reason.trim().to_string());
        }
    }
    errors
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

fn unit_of(file: &Path, folders: &Folders) -> PathBuf {
    let name = fingerprint(&[&file.to_string_lossy()]);
    folders.units.join(format!("{name}.o"))
}

fn index_one(arguments: &[String], file: &Path, folders: &Folders) -> Option<String> {
    let unit = unit_of(file, folders);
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

fn listed(path: PathBuf, lines: impl Iterator<Item = String>) -> Result<String, PortError> {
    written(&path, &lines.collect::<Vec<_>>().join("\n"))?;
    Ok(path.to_string_lossy().to_string())
}

fn whole_module_command(arguments: &[String], folders: &Folders) -> Option<Vec<String>> {
    let (program, rest) = arguments.split_first()?;
    let output = Command::new(program)
        .args(rest)
        .args(["-whole-module-optimization", "-typecheck", "-###"])
        .arg("-index-store-path")
        .arg(&folders.store)
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let printed = String::from_utf8_lossy(&output.stdout).to_string();
    let mut jobs = printed.lines().filter(|line| !line.trim().is_empty());
    let only_job = jobs.next()?;
    jobs.next().is_none().then(|| shell_words(only_job))
}

fn index_in_one_pass(
    arguments: &[String],
    files: &[PathBuf],
    folders: &Folders,
) -> Option<Vec<(PathBuf, Indexed)>> {
    let mut command = whole_module_command(arguments, folders)?;
    let compiled: Vec<String> = arguments
        .iter()
        .filter(|argument| argument.ends_with(SOURCE_ENDING))
        .cloned()
        .collect();
    let units = compiled.iter().map(|file| {
        let unit = unit_of(Path::new(file), folders);
        unit.to_string_lossy().to_string()
    });
    let units = listed(folders.units.join(UNITS_FILE), units).ok()?;
    if let Some(at) = command.iter().position(|word| word == "-filelist") {
        let sources = listed(folders.units.join(SOURCES_FILE), compiled.into_iter()).ok()?;
        *command.get_mut(at + 1)? = sources;
    }
    let before: Vec<String> = files.iter().map(|file| stamp(file)).collect();
    let (program, rest) = command.split_first()?;
    let output = Command::new(program)
        .args(rest)
        .args(["-index-unit-output-path-filelist", &units])
        .output()
        .ok()?;
    let mut errors = first_error_of_each_file(&output.stderr);
    let only_files_with_errors_failed =
        output.status.code() == Some(TYPE_CHECK_FAILED) && !errors.is_empty();
    if !output.status.success() && !only_files_with_errors_failed {
        return None;
    }
    let indexed = files.iter().zip(before).map(|(file, stamp)| {
        let failed = errors.shift_remove(file);
        (file.clone(), Indexed { stamp, failed })
    });
    Some(indexed.collect())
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
    let in_one_pass = (stale.len() > FASTER_IN_ONE_PASS)
        .then(|| index_in_one_pass(arguments, &stale, folders))
        .flatten();
    let indexed = in_one_pass.unwrap_or_else(|| index_all(arguments, stale, folders));
    for (file, indexed) in indexed {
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
