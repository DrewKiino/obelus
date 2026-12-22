use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;

use indexmap::IndexMap;
use serde_json::Value;
use uml::PortError;

use super::project::{Target, XcodeProject};
use super::{Toolchain, fingerprint, shell_words, written};

const STAND_IN_PACKAGE: &str = "AppPackages";
const STAND_IN_TARGET: &str = "Packages";
const FLAGS_FILE: &str = "flags.json";
const KEPT_WITH_VALUE: [&str; 9] = [
    "-I",
    "-F",
    "-Xcc",
    "-module-cache-path",
    "-Fsystem",
    "-Isystem",
    "-plugin-path",
    "-external-plugin-path",
    "-load-plugin-executable",
];
const KEPT_JOINED: [&str; 2] = ["-I/", "-F/"];
const MODULE_MAP_FLAG: &str = "-fmodule-map-file=";
const BUILD_FOLDER: &str = ".build";
const UNREAD_FOLDERS: [&str; 1] = ["repositories"];
const ARTIFACTS_FOLDER: &str = "artifacts";
const PACKAGE_INDEX_FOLDER: &str = "index";
const OBJECT_EXTENSION: &str = "o";

fn normalized(url: &str) -> String {
    url.trim_end_matches('/')
        .trim_end_matches(".git")
        .to_ascii_lowercase()
}

fn identity(url: &str) -> String {
    url.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(url)
        .trim_end_matches(".git")
        .to_string()
}

fn pins(resolved: &str) -> IndexMap<String, String> {
    let document: Value = serde_json::from_str(resolved).unwrap_or_default();
    let pins = document["pins"]
        .as_array()
        .or_else(|| document["object"]["pins"].as_array());
    pins.into_iter()
        .flatten()
        .filter_map(|pin| {
            let location = pin["location"]
                .as_str()
                .or_else(|| pin["repositoryURL"].as_str())?;
            let revision = pin["state"]["revision"].as_str()?;
            Some((normalized(location), revision.to_string()))
        })
        .collect()
}

fn manifest(target: &Target, pins: &IndexMap<String, String>) -> Result<String, PortError> {
    let mut packages: IndexMap<String, String> = IndexMap::new();
    for product in &target.products {
        let revision = pins.get(&normalized(&product.url)).ok_or_else(|| {
            PortError(format!(
                "{} has no pinned version in Package.resolved; open the project in Xcode once so it resolves its packages",
                product.url
            ))
        })?;
        packages.insert(product.url.clone(), revision.clone());
    }
    let dependencies: Vec<String> = packages
        .iter()
        .map(|(url, revision)| format!("        .package(url: {url:?}, revision: {revision:?}),"))
        .collect();
    let products: Vec<String> = target
        .products
        .iter()
        .map(|product| {
            format!(
                "            .product(name: {:?}, package: {:?}),",
                product.name,
                identity(&product.url)
            )
        })
        .collect();
    Ok(format!(
        "// swift-tools-version:6.0\nimport PackageDescription\n\nlet package = Package(\n    name: {STAND_IN_PACKAGE:?},\n    platforms: [{}],\n    dependencies: [\n{}\n    ],\n    targets: [\n        .target(name: {STAND_IN_TARGET:?}, dependencies: [\n{}\n        ]),\n    ]\n)\n",
        target.platform.package_platform(&target.deployment),
        dependencies.join("\n"),
        products.join("\n"),
    ))
}

fn search_flags(command: &[String]) -> Vec<String> {
    let mut kept = Vec::new();
    let mut index = 0;
    while index < command.len() {
        let word = &command[index];
        if KEPT_WITH_VALUE.contains(&word.as_str()) && index + 1 < command.len() {
            kept.push(word.clone());
            kept.push(command[index + 1].clone());
            index += 2;
            continue;
        }
        if KEPT_JOINED.iter().any(|prefix| word.starts_with(prefix)) {
            kept.push(word.clone());
        }
        index += 1;
    }
    kept
}

fn last_error(output: &str) -> String {
    output
        .lines()
        .rev()
        .find(|line| line.contains("error:"))
        .or_else(|| output.lines().rev().find(|line| !line.trim().is_empty()))
        .unwrap_or("no output")
        .trim()
        .to_string()
}

fn build(folder: &Path, target: &Target, toolchain: &Toolchain) -> Result<Vec<String>, PortError> {
    let output = Command::new(&toolchain.swift)
        .args(["build", "-v", "-c", "debug", "--triple"])
        .arg(target.platform.triple(&target.deployment))
        .arg("--sdk")
        .arg(toolchain.sdk(target.platform)?)
        .current_dir(folder)
        .output()
        .map_err(|error| PortError(format!("swift build could not start: {error}")))?;
    let printed = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if !output.status.success() {
        return Err(PortError(format!(
            "the project's packages did not build: {}",
            last_error(&printed)
        )));
    }
    let module_argument = format!("-module-name {STAND_IN_TARGET} ");
    let command = printed
        .lines()
        .find(|line| line.contains(&module_argument))
        .ok_or_else(|| {
            PortError("swift build did not print how it compiles the packages".into())
        })?;
    Ok(search_flags(&shell_words(command)))
}

fn named_paths(flags: &[String]) -> Vec<PathBuf> {
    flags
        .iter()
        .map(|flag| flag.strip_prefix(MODULE_MAP_FLAG).unwrap_or(flag))
        .chain(flags.iter().filter_map(|flag| {
            KEPT_JOINED
                .iter()
                .find_map(|prefix| flag.strip_prefix(&prefix[..2]))
        }))
        .filter(|path| path.starts_with('/'))
        .map(PathBuf::from)
        .collect()
}

fn removed(path: &Path) -> Result<(), PortError> {
    let outcome = if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    outcome.map_err(|error| PortError(format!("{}: {error}", path.display())))
}

fn children(folder: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect()
}

fn trim_unnamed(folder: &Path, named: &[PathBuf], depth: usize) -> Result<(), PortError> {
    for child in children(folder) {
        let holds_named = named.iter().any(|path| path.starts_with(&child));
        if !holds_named {
            removed(&child)?;
        } else if depth > 1 && child.is_dir() && !named.contains(&child) {
            trim_unnamed(&child, named, depth - 1)?;
        }
    }
    Ok(())
}

fn trim_objects(folder: &Path) -> Result<(), PortError> {
    for child in children(folder) {
        if child.is_dir() {
            if child
                .file_name()
                .is_some_and(|name| name == PACKAGE_INDEX_FOLDER)
            {
                removed(&child)?;
            } else {
                trim_objects(&child)?;
            }
        } else if child
            .extension()
            .is_some_and(|extension| extension == OBJECT_EXTENSION)
        {
            removed(&child)?;
        }
    }
    Ok(())
}

fn trim(folder: &Path, target: &Target, flags: &[String]) -> Result<(), PortError> {
    let build = folder.join(BUILD_FOLDER);
    for unread in UNREAD_FOLDERS {
        let path = build.join(unread);
        if path.exists() {
            removed(&path)?;
        }
    }
    let named = named_paths(flags);
    let artifacts = build.join(ARTIFACTS_FOLDER);
    if artifacts.is_dir() {
        trim_unnamed(&artifacts, &named, 4)?;
    }
    let architecture_build = build.join(target.platform.build_folder());
    if architecture_build.is_dir() {
        trim_objects(&architecture_build)?;
    }
    Ok(())
}

pub fn search_paths(
    packages_folder: &Path,
    project: &XcodeProject,
    target: &Target,
    toolchain: &Toolchain,
) -> Result<Vec<String>, PortError> {
    if target.products.is_empty() {
        return Ok(Vec::new());
    }
    let resolved_path = project.resolved.as_ref().ok_or_else(|| {
        PortError(format!(
            "{} has no Package.resolved; open the project in Xcode once so it resolves its packages",
            project.path.display()
        ))
    })?;
    let resolved = std::fs::read_to_string(resolved_path)
        .map_err(|error| PortError(format!("{}: {error}", resolved_path.display())))?;
    let manifest = manifest(target, &pins(&resolved))?;
    let key = fingerprint(&[
        &manifest,
        &resolved,
        &toolchain.compiler,
        &toolchain.sdk(target.platform)?,
    ]);
    let folder: PathBuf = packages_folder.join(&key);
    std::fs::create_dir_all(&folder)
        .map_err(|error| PortError(format!("{}: {error}", folder.display())))?;
    let lock = File::create(folder.with_extension("lock"))
        .map_err(|error| PortError(format!("{}: {error}", folder.display())))?;
    lock.lock()
        .map_err(|error| PortError(format!("{}: {error}", folder.display())))?;
    let flags_file = folder.join(FLAGS_FILE);
    if let Some(flags) = std::fs::read_to_string(&flags_file)
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
    {
        return Ok(flags);
    }
    written(&folder.join("Package.swift"), &manifest)?;
    written(&folder.join("Package.resolved"), &resolved)?;
    written(
        &folder
            .join("Sources")
            .join(STAND_IN_TARGET)
            .join(format!("{STAND_IN_TARGET}.swift")),
        "",
    )?;
    let flags = build(&folder, target, toolchain)?;
    trim(&folder, target, &flags)?;
    written(
        &flags_file,
        &serde_json::to_string(&flags).map_err(|error| PortError(error.to_string()))?,
    )?;
    Ok(flags)
}
