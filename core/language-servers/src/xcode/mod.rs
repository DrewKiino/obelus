mod assets;
mod index;
mod packages;
mod project;

use std::path::{Component, Path, PathBuf};
use std::process::Command;

use indexmap::IndexMap;
use serde_json::json;
use uml::{Halt, PortError};

use super::lsp::{LspServer, Readiness, ServerSpec};
use super::swift::SwiftFolders;
use project::{Platform, Target, XcodeProject};

const XCODE_PROJECT_EXTENSION: &str = "xcodeproj";
const PROJECT_FILE: &str = "project.pbxproj";
const SYMBOLS_FILE: &str = "GeneratedAssetSymbols.swift";
const DATABASE_FOLDER: &str = "db";
const DATABASE_FILE: &str = "compile_commands.json";
const INDEX_DATABASE_FOLDER: &str = "indexdb";

pub struct Toolchain {
    compiler: String,
    swift: String,
    swiftc: String,
    sourcekit_lsp: String,
    ios_sdk: Result<String, String>,
    macos_sdk: Result<String, String>,
}

fn xcode_tool(name: &str) -> Result<String, PortError> {
    let output = Command::new("xcrun")
        .args(["--find", name])
        .output()
        .map_err(|error| PortError(format!("xcrun could not start: {error}")))?;
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if output.status.success() && !path.is_empty() {
        Ok(path)
    } else {
        Err(PortError(format!("Xcode has no {name}")))
    }
}

fn sdk_path(sdk: &str) -> Result<String, String> {
    let output = Command::new("xcrun")
        .args(["--sdk", sdk, "--show-sdk-path"])
        .output()
        .map_err(|error| format!("xcrun could not start: {error}"))?;
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if output.status.success() && !path.is_empty() {
        Ok(path)
    } else {
        Err(format!("Xcode has no {sdk} SDK installed"))
    }
}

impl Toolchain {
    fn find() -> Result<Toolchain, PortError> {
        let swiftc = xcode_tool("swiftc")?;
        let output = Command::new(&swiftc)
            .arg("--version")
            .output()
            .map_err(|error| PortError(format!("swiftc could not start: {error}")))?;
        Ok(Toolchain {
            compiler: String::from_utf8_lossy(&output.stdout).trim().to_string(),
            swift: xcode_tool("swift")?,
            swiftc,
            sourcekit_lsp: xcode_tool("sourcekit-lsp")?,
            ios_sdk: sdk_path(Platform::Ios.sdk()),
            macos_sdk: sdk_path(Platform::Macos.sdk()),
        })
    }

    pub fn sdk(&self, platform: Platform) -> Result<String, PortError> {
        match platform {
            Platform::Ios => self.ios_sdk.clone(),
            Platform::Macos => self.macos_sdk.clone(),
        }
        .map_err(PortError)
    }
}

pub fn fingerprint(parts: &[&str]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part.bytes().chain(std::iter::once(0)) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

pub fn written(path: &Path, content: &str) -> Result<bool, PortError> {
    if std::fs::read_to_string(path).is_ok_and(|known| known == content) {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| PortError(format!("{}: {error}", parent.display())))?;
    }
    std::fs::write(path, content)
        .map_err(|error| PortError(format!("{}: {error}", path.display())))?;
    Ok(true)
}

pub fn shell_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    let mut chars = line.chars();
    while let Some(ch) = chars.next() {
        match (quote, ch) {
            (Some(open), _) if ch == open => quote = None,
            (Some('"'), '\\') | (None, '\\') => {
                if let Some(next) = chars.next() {
                    word.push(next);
                }
                started = true;
            }
            (Some(_), _) => word.push(ch),
            (None, '\'' | '"') => {
                quote = Some(ch);
                started = true;
            }
            (None, _) if ch.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            (None, _) => {
                word.push(ch);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

fn relative_from(base: &Path, target: &Path) -> PathBuf {
    let base: Vec<Component> = base.components().collect();
    let target: Vec<Component> = target.components().collect();
    let shared = base
        .iter()
        .zip(&target)
        .take_while(|(left, right)| left == right)
        .count();
    let mut relative = PathBuf::new();
    for _ in shared..base.len() {
        relative.push("..");
    }
    for component in &target[shared..] {
        relative.push(component.as_os_str());
    }
    relative
}

fn stamp_of(path: &Path) -> String {
    std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .map(|modified| format!("{modified:?}"))
        .unwrap_or_default()
}

struct Prepared {
    inputs: String,
    outcome: Result<IndexMap<PathBuf, String>, String>,
}

struct TargetState {
    folder: PathBuf,
    server: Option<LspServer>,
    database_key: String,
    prepared: Option<Prepared>,
}

struct ProjectState {
    stamp: String,
    project: XcodeProject,
    targets: IndexMap<String, TargetState>,
}

pub struct Xcode {
    folder: PathBuf,
    halt: Halt,
    folders: SwiftFolders,
    toolchain: Option<Toolchain>,
    projects: IndexMap<PathBuf, ProjectState>,
}

fn projects_in(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == XCODE_PROJECT_EXTENSION)
        })
        .collect();
    found.sort();
    found
}

pub fn holds_xcode_project(folder: &Path) -> bool {
    !projects_in(folder).is_empty()
}

fn compile_arguments(
    target: &Target,
    toolchain: &Toolchain,
    package_flags: &[String],
    symbols: &Path,
) -> Result<Vec<String>, PortError> {
    let mut arguments = vec![
        toolchain.swiftc.clone(),
        "-module-name".to_string(),
        target.module.clone(),
        "-swift-version".to_string(),
        target.swift_version.clone(),
        "-sdk".to_string(),
        toolchain.sdk(target.platform)?,
        "-target".to_string(),
        target.platform.triple(&target.deployment),
    ];
    for condition in &target.conditions {
        arguments.push("-D".to_string());
        arguments.push(condition.clone());
    }
    arguments.extend(package_flags.iter().cloned());
    arguments.extend(target.linked_flags.iter().cloned());
    for framework in &target.framework_paths {
        arguments.push("-F".to_string());
        arguments.push(framework.to_string_lossy().to_string());
    }
    arguments.extend(
        target
            .sources
            .iter()
            .map(|source| source.to_string_lossy().to_string()),
    );
    arguments.push(symbols.to_string_lossy().to_string());
    Ok(arguments)
}

fn database(project: &XcodeProject, target: &Target, arguments: &[String], store: &Path) -> String {
    let mut with_store = arguments.to_vec();
    with_store.push("-index-store-path".to_string());
    with_store.push(store.to_string_lossy().to_string());
    let entries: Vec<serde_json::Value> = target
        .sources
        .iter()
        .map(|source| {
            json!({
                "directory": project.folder,
                "file": source,
                "arguments": with_store,
            })
        })
        .collect();
    serde_json::Value::Array(entries).to_string()
}

impl Xcode {
    pub fn new(folder: &Path, folders: &SwiftFolders, halt: &Halt) -> Xcode {
        Xcode {
            folder: folder.to_path_buf(),
            halt: halt.clone(),
            folders: folders.clone(),
            toolchain: None,
            projects: IndexMap::new(),
        }
    }

    fn project_holding(
        &mut self,
        holder: &Path,
        file: &Path,
    ) -> Result<(PathBuf, String), PortError> {
        for path in projects_in(holder) {
            let stamp = stamp_of(&path.join(PROJECT_FILE));
            let current = self
                .projects
                .get(&path)
                .is_some_and(|state| state.stamp == stamp);
            if !current {
                let project = XcodeProject::read(&path)?;
                let targets = self
                    .projects
                    .shift_remove(&path)
                    .map(|state| state.targets)
                    .unwrap_or_default();
                self.projects.insert(
                    path.clone(),
                    ProjectState {
                        stamp,
                        project,
                        targets,
                    },
                );
            }
            if let Some(target) = self.projects[&path].project.target_of(file) {
                return Ok((path, target.name.clone()));
            }
        }
        Err(PortError(
            "the file is in no target of its Xcode project".to_string(),
        ))
    }

    pub fn in_test_target(&mut self, holder: &Path, path: &str) -> bool {
        let file = self.folder.join(path);
        match self.project_holding(holder, &file) {
            Ok((project_path, target_name)) => self.projects[&project_path]
                .project
                .targets
                .iter()
                .any(|target| target.name == target_name && target.test),
            Err(_) => projects_in(holder)
                .iter()
                .filter_map(|path| self.projects.get(path))
                .find_map(|state| state.project.target_beside(&file))
                .is_some_and(|target| target.test),
        }
    }

    pub fn server_for(&mut self, holder: &Path, path: &str) -> Result<&mut LspServer, PortError> {
        let file = self.folder.join(path);
        if self.toolchain.is_none() {
            self.toolchain = Some(Toolchain::find()?);
        }
        let (project_path, target_name) = self.project_holding(holder, &file)?;
        let toolchain = self
            .toolchain
            .as_ref()
            .ok_or_else(|| PortError("no Swift toolchain".into()))?;
        let state = self
            .projects
            .get_mut(&project_path)
            .ok_or_else(|| PortError("the Xcode project was not read".into()))?;
        let project = &state.project;
        let target = project
            .targets
            .iter()
            .find(|target| target.name == target_name)
            .ok_or_else(|| PortError("the target was not read".into()))?;
        let target_state =
            state
                .targets
                .entry(target_name.clone())
                .or_insert_with(|| TargetState {
                    folder: self.folders.indexes.join(fingerprint(&[
                        &project.path.to_string_lossy(),
                        &target.name,
                    ])),
                    server: None,
                    database_key: String::new(),
                    prepared: None,
                });
        let failed = prepare(
            &self.folder,
            &self.folders.packages,
            project,
            target,
            toolchain,
            target_state,
            &self.halt,
        )?;
        if let Some(reason) = failed.get(&file) {
            return Err(PortError(format!("the file does not type-check: {reason}")));
        }
        target_state
            .server
            .as_mut()
            .ok_or_else(|| PortError("sourcekit-lsp is not running".into()))
    }
}

fn prepare(
    watch_folder: &Path,
    packages_folder: &Path,
    project: &XcodeProject,
    target: &Target,
    toolchain: &Toolchain,
    state: &mut TargetState,
    halt: &Halt,
) -> Result<IndexMap<PathBuf, String>, PortError> {
    let resolved_stamp = project
        .resolved
        .as_deref()
        .map(stamp_of)
        .unwrap_or_default();
    let inputs = fingerprint(&[&stamp_of(&project.path.join(PROJECT_FILE)), &resolved_stamp]);
    if let Some(Prepared {
        inputs: known,
        outcome: Err(reason),
    }) = &state.prepared
        && *known == inputs
    {
        return Err(PortError(reason.clone()));
    }
    let outcome = refresh(
        watch_folder,
        packages_folder,
        project,
        target,
        toolchain,
        state,
        halt,
    );
    state.prepared = Some(Prepared {
        inputs,
        outcome: outcome.clone().map_err(|error| error.0),
    });
    outcome
}

fn refresh(
    watch_folder: &Path,
    packages_folder: &Path,
    project: &XcodeProject,
    target: &Target,
    toolchain: &Toolchain,
    state: &mut TargetState,
    halt: &Halt,
) -> Result<IndexMap<PathBuf, String>, PortError> {
    let package_flags = packages::search_paths(packages_folder, project, target, toolchain)?;
    let symbols = state.folder.join(SYMBOLS_FILE);
    let symbols_text = assets::symbols(&target.asset_catalogs, target.platform);
    written(&symbols, &symbols_text)?;
    let arguments = compile_arguments(target, toolchain, &package_flags, &symbols)?;
    let folders = index::Folders::in_folder(&state.folder);
    let mut sources = target.sources.clone();
    sources.retain(|source| source.is_file());
    let refreshed = index::refresh(&arguments, &symbols_text, &sources, &folders)?;
    let database_key = fingerprint(&[
        &arguments.join("\n"),
        &folders.store.to_string_lossy(),
        &project.folder.to_string_lossy(),
    ]);
    let database_folder = state.folder.join(DATABASE_FOLDER);
    if database_key != state.database_key {
        let database_text = database(project, target, &arguments, &folders.store);
        written(&database_folder.join(DATABASE_FILE), &database_text)?;
        state.database_key = database_key;
        state.server = None;
    }
    if refreshed.changed {
        state.server = None;
    }
    if state.server.is_none() {
        state.server = Some(LspServer::start(
            watch_folder,
            ServerSpec {
                language_id: |_| "swift",
                command: vec![
                    toolchain.sourcekit_lsp.clone(),
                    "--default-workspace-type".into(),
                    "compilationDatabase".into(),
                    "--compilation-db-search-path".into(),
                    relative_from(watch_folder, &database_folder)
                        .to_string_lossy()
                        .to_string(),
                ],
                environment: Vec::new(),
                initialization_options: json!({
                    "index": {
                        "indexStorePath": folders.store,
                        "indexDatabasePath": state.folder.join(INDEX_DATABASE_FOLDER),
                    }
                }),
                ready: Readiness::Initialized,
            },
            halt,
        )?);
    }
    Ok(refreshed.failed)
}
