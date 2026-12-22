use std::path::{Path, PathBuf};
use std::process::Command;

use indexmap::{IndexMap, IndexSet};
use serde_json::{Map, Value};
use uml::PortError;

const PROJECT_FILE: &str = "project.pbxproj";
const INHERITED: &str = "$(inherited)";
const DEBUG_CONFIGURATION: &str = "Debug";
const APPLICATION_TYPE: &str = "com.apple.product-type.application";
const TEST_TYPES: [&str; 2] = [
    "com.apple.product-type.bundle.unit-test",
    "com.apple.product-type.bundle.ui-testing",
];
const SWIFT_EXTENSION: &str = "swift";
const ASSET_CATALOG_EXTENSION: &str = "xcassets";
const XCFRAMEWORK_EXTENSION: &str = "xcframework";
const FRAMEWORK_EXTENSION: &str = "framework";
const SYNCHRONIZED_GROUP: &str = "PBXFileSystemSynchronizedRootGroup";
const RESOLVED_PACKAGES: &str = "project.xcworkspace/xcshareddata/swiftpm/Package.resolved";
const PROJECT_FOLDER_SETTINGS: [&str; 2] = ["$(SRCROOT)", "$(PROJECT_DIR)"];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Platform {
    Ios,
    Macos,
}

impl Platform {
    pub fn sdk(self) -> &'static str {
        match self {
            Platform::Ios => "iphonesimulator",
            Platform::Macos => "macosx",
        }
    }

    pub fn triple(self, version: &str) -> String {
        let architecture = host_architecture();
        match self {
            Platform::Ios => format!("{architecture}-apple-ios{version}-simulator"),
            Platform::Macos => format!("{architecture}-apple-macosx{version}"),
        }
    }

    fn xcframework_platform(self) -> (&'static str, Option<&'static str>) {
        match self {
            Platform::Ios => ("ios", Some("simulator")),
            Platform::Macos => ("macos", None),
        }
    }

    pub fn build_folder(self) -> String {
        let architecture = host_architecture();
        match self {
            Platform::Ios => format!("{architecture}-apple-ios-simulator"),
            Platform::Macos => format!("{architecture}-apple-macosx"),
        }
    }

    pub fn package_platform(self, version: &str) -> String {
        match self {
            Platform::Ios => format!(".iOS(\"{version}\")"),
            Platform::Macos => format!(".macOS(\"{version}\")"),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Product {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug)]
pub struct Target {
    pub name: String,
    pub module: String,
    pub sources: Vec<PathBuf>,
    pub asset_catalogs: Vec<PathBuf>,
    pub products: Vec<Product>,
    pub platform: Platform,
    pub deployment: String,
    pub swift_version: String,
    pub conditions: Vec<String>,
    pub framework_paths: Vec<PathBuf>,
    pub linked_flags: Vec<String>,
    application: bool,
    pub test: bool,
}

pub struct XcodeProject {
    pub path: PathBuf,
    pub folder: PathBuf,
    pub targets: Vec<Target>,
    pub resolved: Option<PathBuf>,
}

type Objects = Map<String, Value>;

fn text<'a>(object: &'a Value, key: &str) -> Option<&'a str> {
    object.get(key).and_then(Value::as_str)
}

fn ids<'a>(object: &'a Value, key: &str) -> impl Iterator<Item = &'a str> {
    object
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

fn words(value: &Value) -> Vec<String> {
    match value {
        Value::String(line) => line.split_whitespace().map(str::to_string).collect(),
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

fn host_architecture() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        other => other,
    }
}

fn plist(path: &Path) -> Option<Value> {
    let output = Command::new("plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(path)
        .output()
        .ok()?;
    serde_json::from_slice(&output.stdout).ok()
}

fn slice_flags(xcframework: &Path, platform: Platform) -> Vec<String> {
    let (wanted, variant) = platform.xcframework_platform();
    let Some(info) = plist(&xcframework.join("Info.plist")) else {
        return Vec::new();
    };
    let slice = info["AvailableLibraries"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|library| {
            text(library, "SupportedPlatform") == Some(wanted)
                && text(library, "SupportedPlatformVariant") == variant
                && ids(library, "SupportedArchitectures").any(|found| found == host_architecture())
        });
    let Some(slice) = slice else {
        return Vec::new();
    };
    let folder = xcframework.join(text(slice, "LibraryIdentifier").unwrap_or_default());
    let library = text(slice, "LibraryPath").unwrap_or_default();
    if has_extension(Path::new(library), FRAMEWORK_EXTENSION) {
        return vec!["-F".to_string(), folder.to_string_lossy().to_string()];
    }
    match text(slice, "HeadersPath") {
        Some(headers) => vec![
            "-I".to_string(),
            folder.join(headers).to_string_lossy().to_string(),
        ],
        None => Vec::new(),
    }
}

fn read_objects(path: &Path) -> Result<(Objects, String), PortError> {
    let file = path.join(PROJECT_FILE);
    let output = Command::new("plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(&file)
        .output()
        .map_err(|error| PortError(format!("plutil could not start: {error}")))?;
    if !output.status.success() {
        return Err(PortError(format!(
            "{} could not be read: {}",
            file.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let mut document: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| PortError(format!("{}: {error}", file.display())))?;
    let root = text(&document, "rootObject")
        .unwrap_or_default()
        .to_string();
    match document.get_mut("objects").map(Value::take) {
        Some(Value::Object(objects)) => Ok((objects, root)),
        _ => Err(PortError(format!("{} holds no objects", file.display()))),
    }
}

struct Locations<'a> {
    objects: &'a Objects,
    folder: &'a Path,
    parents: IndexMap<&'a str, &'a str>,
}

impl<'a> Locations<'a> {
    fn new(objects: &'a Objects, folder: &'a Path) -> Locations<'a> {
        let mut parents = IndexMap::new();
        for (id, object) in objects {
            for child in ids(object, "children") {
                parents.insert(child, id.as_str());
            }
        }
        Locations {
            objects,
            folder,
            parents,
        }
    }

    fn of(&self, id: &str) -> Option<PathBuf> {
        let object = self.objects.get(id)?;
        let own = text(object, "path").unwrap_or_default();
        match text(object, "sourceTree")? {
            "<group>" => {
                let base = match self.parents.get(id) {
                    Some(parent) => self.of(parent)?,
                    None => self.folder.to_path_buf(),
                };
                Some(base.join(own))
            }
            "SOURCE_ROOT" => Some(self.folder.join(own)),
            "<absolute>" => Some(PathBuf::from(own)),
            _ => None,
        }
    }
}

fn debug_settings(objects: &Objects, list: Option<&str>) -> Map<String, Value> {
    let Some(list) = list.and_then(|id| objects.get(id)) else {
        return Map::new();
    };
    let configurations: Vec<&Value> = ids(list, "buildConfigurations")
        .filter_map(|id| objects.get(id))
        .collect();
    configurations
        .iter()
        .find(|configuration| text(configuration, "name") == Some(DEBUG_CONFIGURATION))
        .or(configurations.first())
        .and_then(|configuration| configuration.get("buildSettings"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

struct Settings {
    project: Map<String, Value>,
    target: Map<String, Value>,
}

impl Settings {
    fn words(&self, key: &str) -> Vec<String> {
        let own = self.target.get(key).map(words);
        let inherited: Vec<String> = self
            .project
            .get(key)
            .map(words)
            .unwrap_or_default()
            .into_iter()
            .filter(|word| word != INHERITED)
            .collect();
        match own {
            None => inherited,
            Some(own) => own
                .into_iter()
                .flat_map(|word| {
                    if word == INHERITED {
                        inherited.clone()
                    } else {
                        vec![word]
                    }
                })
                .collect(),
        }
    }

    fn value(&self, key: &str) -> Option<String> {
        let found = self.words(key);
        (!found.is_empty()).then(|| found.join(" "))
    }
}

fn c99_identifier(name: &str) -> String {
    let mut identifier: String = name
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect();
    if identifier.starts_with(|ch: char| ch.is_ascii_digit()) {
        identifier.insert(0, '_');
    }
    identifier
}

fn module_name(settings: &Settings, target_name: &str) -> String {
    let product = settings
        .value("PRODUCT_NAME")
        .unwrap_or_else(|| target_name.to_string())
        .replace("$(TARGET_NAME)", target_name);
    match settings.value("PRODUCT_MODULE_NAME") {
        Some(module) if !module.contains("$(") => module,
        _ => c99_identifier(&product),
    }
}

fn platform_of(settings: &Settings) -> Platform {
    let sdk = settings.value("SDKROOT").unwrap_or_default();
    let named = if sdk.is_empty() || sdk == "auto" {
        settings
            .words("SUPPORTED_PLATFORMS")
            .into_iter()
            .next()
            .unwrap_or_default()
    } else {
        sdk
    };
    if named.starts_with("macosx") {
        Platform::Macos
    } else {
        Platform::Ios
    }
}

fn package_urls(objects: &Objects) -> IndexMap<&str, &str> {
    objects
        .iter()
        .filter(|(_, object)| text(object, "isa") == Some("XCRemoteSwiftPackageReference"))
        .filter_map(|(id, object)| Some((id.as_str(), text(object, "repositoryURL")?)))
        .collect()
}

fn phase_files<'a>(objects: &'a Objects, target: &'a Value, isa: &str) -> Vec<&'a str> {
    ids(target, "buildPhases")
        .filter_map(|id| objects.get(id))
        .filter(|phase| text(phase, "isa") == Some(isa))
        .flat_map(|phase| ids(phase, "files"))
        .filter_map(|id| objects.get(id))
        .filter_map(|file| text(file, "fileRef"))
        .collect()
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension().is_some_and(|found| found == extension)
}

fn is_swift_file(path: &Path) -> bool {
    path.is_file() && has_extension(path, SWIFT_EXTENSION)
}

fn is_asset_catalog(path: &Path) -> bool {
    path.is_dir() && has_extension(path, ASSET_CATALOG_EXTENSION)
}

fn members_under(path: &Path, wanted: fn(&Path) -> bool) -> Vec<PathBuf> {
    if wanted(path) {
        return vec![path.to_path_buf()];
    }
    if path.is_file() {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return Vec::new();
    };
    let mut members: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        .flat_map(|entry| members_under(&entry.path(), wanted))
        .collect();
    members.sort();
    members
}

fn synchronized_members(
    objects: &Objects,
    locations: &Locations<'_>,
    (target_id, target): (&str, &Value),
    wanted: fn(&Path) -> bool,
) -> Vec<PathBuf> {
    let own_groups: Vec<&str> = ids(target, "fileSystemSynchronizedGroups").collect();
    objects
        .iter()
        .filter(|(_, group)| text(group, "isa") == Some(SYNCHRONIZED_GROUP))
        .filter_map(|(id, group)| {
            let folder = locations.of(id)?;
            let exceptions: Vec<PathBuf> = ids(group, "exceptions")
                .filter_map(|id| objects.get(id))
                .filter(|set| text(set, "target") == Some(target_id))
                .flat_map(|set| ids(set, "membershipExceptions"))
                .map(|path| folder.join(path))
                .collect();
            let files: Vec<PathBuf> = if own_groups.contains(&id.as_str()) {
                members_under(&folder, wanted)
                    .into_iter()
                    .filter(|file| !exceptions.iter().any(|left_out| file.starts_with(left_out)))
                    .collect()
            } else {
                exceptions
                    .iter()
                    .flat_map(|added| members_under(added, wanted))
                    .collect()
            };
            Some(files)
        })
        .flatten()
        .collect()
}

fn read_target(
    objects: &Objects,
    project_settings: &Map<String, Value>,
    locations: &Locations<'_>,
    packages: &IndexMap<&str, &str>,
    target_id: &str,
    target: &Value,
) -> Option<Target> {
    if text(target, "isa") != Some("PBXNativeTarget") {
        return None;
    }
    let name = text(target, "name")?.to_string();
    let settings = Settings {
        project: project_settings.clone(),
        target: debug_settings(objects, text(target, "buildConfigurationList")),
    };
    let platform = platform_of(&settings);
    let deployment_key = match platform {
        Platform::Ios => "IPHONEOS_DEPLOYMENT_TARGET",
        Platform::Macos => "MACOSX_DEPLOYMENT_TARGET",
    };
    let sources: IndexSet<PathBuf> = phase_files(objects, target, "PBXSourcesBuildPhase")
        .into_iter()
        .filter_map(|id| locations.of(id))
        .filter(|path| has_extension(path, SWIFT_EXTENSION))
        .chain(synchronized_members(
            objects,
            locations,
            (target_id, target),
            is_swift_file,
        ))
        .collect();
    let asset_catalogs: IndexSet<PathBuf> = phase_files(objects, target, "PBXResourcesBuildPhase")
        .into_iter()
        .filter_map(|id| locations.of(id))
        .filter(|path| has_extension(path, ASSET_CATALOG_EXTENSION))
        .chain(synchronized_members(
            objects,
            locations,
            (target_id, target),
            is_asset_catalog,
        ))
        .collect();
    let linked_flags = phase_files(objects, target, "PBXFrameworksBuildPhase")
        .into_iter()
        .filter_map(|id| locations.of(id))
        .filter(|path| has_extension(path, XCFRAMEWORK_EXTENSION))
        .flat_map(|path| slice_flags(&path, platform))
        .collect();
    let products = ids(target, "packageProductDependencies")
        .filter_map(|id| objects.get(id))
        .filter_map(|dependency| {
            let url = packages.get(text(dependency, "package")?)?;
            Some(Product {
                name: text(dependency, "productName")?.to_string(),
                url: url.to_string(),
            })
        })
        .collect();
    let framework_paths = settings
        .words("FRAMEWORK_SEARCH_PATHS")
        .into_iter()
        .map(|path| {
            PROJECT_FOLDER_SETTINGS
                .iter()
                .fold(path.trim_matches('"').to_string(), |path, setting| {
                    path.replace(setting, &locations.folder.to_string_lossy())
                })
        })
        .filter(|path| !path.contains("$("))
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .collect();
    Some(Target {
        module: module_name(&settings, &name),
        deployment: settings.value(deployment_key).unwrap_or_default(),
        swift_version: settings
            .value("SWIFT_VERSION")
            .map(|version| version.split('.').next().unwrap_or("5").to_string())
            .unwrap_or_else(|| "5".to_string()),
        conditions: settings.words("SWIFT_ACTIVE_COMPILATION_CONDITIONS"),
        application: text(target, "productType") == Some(APPLICATION_TYPE),
        test: text(target, "productType").is_some_and(|kind| TEST_TYPES.contains(&kind)),
        name,
        sources: sources.into_iter().collect(),
        asset_catalogs: asset_catalogs.into_iter().collect(),
        products,
        platform,
        framework_paths,
        linked_flags,
    })
}

impl XcodeProject {
    pub fn read(path: &Path) -> Result<XcodeProject, PortError> {
        let folder = path
            .parent()
            .ok_or_else(|| PortError(format!("{} has no folder", path.display())))?
            .to_path_buf();
        let (objects, root) = read_objects(path)?;
        let root = objects
            .get(&root)
            .ok_or_else(|| PortError(format!("{} has no root object", path.display())))?;
        let project_settings = debug_settings(&objects, text(root, "buildConfigurationList"));
        let locations = Locations::new(&objects, &folder);
        let packages = package_urls(&objects);
        let targets = ids(root, "targets")
            .filter_map(|id| objects.get(id).map(|target| (id, target)))
            .filter_map(|(id, target)| {
                read_target(
                    &objects,
                    &project_settings,
                    &locations,
                    &packages,
                    id,
                    target,
                )
            })
            .collect();
        let resolved = Some(path.join(RESOLVED_PACKAGES)).filter(|resolved| resolved.is_file());
        Ok(XcodeProject {
            path: path.to_path_buf(),
            folder,
            targets,
            resolved,
        })
    }

    pub fn target_of(&self, file: &Path) -> Option<&Target> {
        let holds = |target: &&Target| target.sources.iter().any(|source| source == file);
        self.targets
            .iter()
            .filter(|target| target.application)
            .find(holds)
            .or_else(|| self.targets.iter().find(holds))
    }

    pub fn target_beside(&self, file: &Path) -> Option<&Target> {
        file.ancestors()
            .skip(1)
            .take_while(|folder| *folder != self.folder)
            .find_map(|folder| {
                self.targets.iter().find(|target| {
                    target
                        .sources
                        .iter()
                        .any(|source| source.starts_with(folder))
                })
            })
    }
}
