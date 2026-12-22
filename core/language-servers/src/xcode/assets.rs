use std::path::Path;

use indexmap::IndexMap;

use super::project::Platform;

const COLOR_SET: &str = "colorset";
const IMAGE_SET: &str = "imageset";
const SYMBOL_SET: &str = "symbolset";
const COLOR_SUFFIX: &str = "Color";
const IMAGE_SUFFIX: &str = "Image";
const NAMESPACE_KEY: &str = "provides-namespace";

#[derive(Default)]
struct Assets {
    colors: IndexMap<String, String>,
    images: IndexMap<String, String>,
}

fn lower_camel(name: &str, suffix: &str) -> Option<String> {
    let parts: Vec<&str> = name
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect();
    let mut joined = String::new();
    for (index, part) in parts.iter().enumerate() {
        if index == 0 {
            joined.push_str(&lower_leading(part));
        } else {
            let mut chars = part.chars();
            if let Some(first) = chars.next() {
                joined.push(first.to_ascii_uppercase());
                joined.push_str(chars.as_str());
            }
        }
    }
    if let Some(stripped) = joined.strip_suffix(suffix)
        && !stripped.is_empty()
    {
        joined = stripped.to_string();
    }
    if joined.starts_with(|ch: char| ch.is_ascii_digit()) {
        joined.insert(0, '_');
    }
    (!joined.is_empty()).then_some(joined)
}

fn lower_leading(part: &str) -> String {
    let chars: Vec<char> = part.chars().collect();
    let upper_run = chars
        .iter()
        .take_while(|ch| ch.is_ascii_uppercase())
        .count();
    let lowered = match upper_run {
        0 => 0,
        run if run == chars.len() => run,
        1 => 1,
        run => run - 1,
    };
    chars
        .iter()
        .enumerate()
        .map(|(index, ch)| {
            if index < lowered {
                ch.to_ascii_lowercase()
            } else {
                *ch
            }
        })
        .collect()
}

fn swift_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn provides_namespace(folder: &Path) -> bool {
    std::fs::read_to_string(folder.join("Contents.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|contents| contents["properties"][NAMESPACE_KEY].as_bool())
        .unwrap_or(false)
}

fn collect(folder: &Path, assets: &mut Assets) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
    entries.sort();
    for path in entries {
        if !path.is_dir() {
            continue;
        }
        let Some(stem) = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string())
        else {
            continue;
        };
        match path
            .extension()
            .map(|found| found.to_string_lossy().to_string())
        {
            Some(found) if found == COLOR_SET => {
                if let Some(symbol) = lower_camel(&stem, COLOR_SUFFIX) {
                    assets.colors.entry(symbol).or_insert(stem);
                }
            }
            Some(found) if found == IMAGE_SET || found == SYMBOL_SET => {
                if let Some(symbol) = lower_camel(&stem, IMAGE_SUFFIX) {
                    assets.images.entry(symbol).or_insert(stem);
                }
            }
            Some(_) => {}
            None if provides_namespace(&path) => {}
            None => collect(&path, assets),
        }
    }
}

fn color_lines(assets: &Assets, platform: Platform, out: &mut Vec<String>) {
    let (kit_color, kit) = match platform {
        Platform::Ios => ("UIColor", "UIKit"),
        Platform::Macos => ("NSColor", "AppKit"),
    };
    out.push("extension DeveloperToolsSupport.ColorResource {".into());
    for (symbol, name) in &assets.colors {
        out.push(format!(
            "    static let {symbol} = DeveloperToolsSupport.ColorResource(name: {}, bundle: resourceBundle)",
            swift_string(name)
        ));
    }
    out.push("}".into());
    out.push("extension SwiftUI.Color {".into());
    for symbol in assets.colors.keys() {
        out.push(format!(
            "    static var {symbol}: SwiftUI.Color {{ .init(.{symbol}) }}"
        ));
    }
    out.push("}".into());
    out.push("extension SwiftUI.ShapeStyle where Self == SwiftUI.Color {".into());
    for symbol in assets.colors.keys() {
        out.push(format!(
            "    static var {symbol}: SwiftUI.Color {{ .init(.{symbol}) }}"
        ));
    }
    out.push("}".into());
    out.push(format!("extension {kit}.{kit_color} {{"));
    for symbol in assets.colors.keys() {
        out.push(format!(
            "    static var {symbol}: {kit}.{kit_color} {{ .init(resource: .{symbol}) }}"
        ));
    }
    out.push("}".into());
}

fn image_lines(assets: &Assets, platform: Platform, out: &mut Vec<String>) {
    let (kit_image, kit) = match platform {
        Platform::Ios => ("UIImage", "UIKit"),
        Platform::Macos => ("NSImage", "AppKit"),
    };
    out.push("extension DeveloperToolsSupport.ImageResource {".into());
    for (symbol, name) in &assets.images {
        out.push(format!(
            "    static let {symbol} = DeveloperToolsSupport.ImageResource(name: {}, bundle: resourceBundle)",
            swift_string(name)
        ));
    }
    out.push("}".into());
    out.push(format!("extension {kit}.{kit_image} {{"));
    for symbol in assets.images.keys() {
        out.push(format!(
            "    static var {symbol}: {kit}.{kit_image} {{ .init(resource: .{symbol}) }}"
        ));
    }
    out.push("}".into());
}

pub fn symbols(catalogs: &[impl AsRef<Path>], platform: Platform) -> String {
    let mut assets = Assets::default();
    for catalog in catalogs {
        collect(catalog.as_ref(), &mut assets);
    }
    let kit = match platform {
        Platform::Ios => "UIKit",
        Platform::Macos => "AppKit",
    };
    let mut out = vec![
        "import DeveloperToolsSupport".to_string(),
        "import Foundation".to_string(),
        "import SwiftUI".to_string(),
        format!("import {kit}"),
        "private let resourceBundle = Foundation.Bundle.main".to_string(),
    ];
    color_lines(&assets, platform, &mut out);
    image_lines(&assets, platform, &mut out);
    out.push(String::new());
    out.join("\n")
}
