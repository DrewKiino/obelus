use std::cell::Cell;
use std::sync::LazyLock;

use regex::Regex;
use ttf_parser::Face;

pub(super) const CODE_SCALE: f64 = 0.94;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Family {
    Sans,
    Mono,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Weight {
    Regular,
    SemiBold,
    Bold,
}

const FONT_FILES: [&[u8]; 6] = [
    include_bytes!("../../assets/fonts/Geist-Regular.ttf"),
    include_bytes!("../../assets/fonts/Geist-SemiBold.ttf"),
    include_bytes!("../../assets/fonts/Geist-Bold.ttf"),
    include_bytes!("../../assets/fonts/GeistMono-Regular.ttf"),
    include_bytes!("../../assets/fonts/GeistMono-SemiBold.ttf"),
    include_bytes!("../../assets/fonts/GeistMono-Bold.ttf"),
];

static FACES: LazyLock<Vec<Face<'static>>> = LazyLock::new(|| {
    FONT_FILES
        .iter()
        .map(|bytes| Face::parse(bytes, 0).expect("bundled Geist font parses"))
        .collect()
});

thread_local! {
    static USED_FACES: Cell<u8> = const { Cell::new(0) };
}

pub(super) const FACE_ORDER: [(Family, Weight); 6] = [
    (Family::Sans, Weight::Regular),
    (Family::Sans, Weight::SemiBold),
    (Family::Sans, Weight::Bold),
    (Family::Mono, Weight::Regular),
    (Family::Mono, Weight::SemiBold),
    (Family::Mono, Weight::Bold),
];

fn face_index(family: Family, weight: Weight) -> usize {
    FACE_ORDER
        .iter()
        .position(|&face| face == (family, weight))
        .unwrap_or(0)
}

pub(super) fn forget_used_faces() {
    USED_FACES.with(|used| used.set(0));
}

pub(super) fn used_faces() -> Vec<(Family, Weight)> {
    let used = USED_FACES.with(Cell::get);
    FACE_ORDER
        .iter()
        .enumerate()
        .filter(|(index, _)| used & (1 << index) != 0)
        .map(|(_, &face)| face)
        .collect()
}

pub(super) fn font_file(family: Family, weight: Weight) -> &'static [u8] {
    FONT_FILES[face_index(family, weight)]
}

pub(super) fn face(family: Family, weight: Weight) -> &'static Face<'static> {
    let index = face_index(family, weight);
    USED_FACES.with(|used| used.set(used.get() | (1 << index)));
    &FACES[index]
}

pub(super) fn plain_width(text: &str, size: f64, weight: Weight, family: Family) -> f64 {
    let face = face(family, weight);
    let fallback = face.glyph_index('?');
    let units: u64 = text
        .chars()
        .map(|ch| {
            face.glyph_index(ch)
                .or(fallback)
                .and_then(|glyph| face.glyph_hor_advance(glyph))
                .map_or(0, u64::from)
        })
        .sum();
    units as f64 * size / f64::from(face.units_per_em())
}

pub(super) fn sans_width(text: &str, size: f64, weight: Weight) -> f64 {
    plain_width(text, size, weight, Family::Sans)
}

pub(super) fn rich_width(text: &str, size: f64, weight: Weight) -> f64 {
    text.split('`')
        .enumerate()
        .map(|(index, piece)| {
            if index % 2 == 1 {
                plain_width(piece, size * CODE_SCALE, weight, Family::Mono)
            } else {
                plain_width(piece, size, weight, Family::Sans)
            }
        })
        .sum()
}

pub(super) fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(super) fn esc_attr(text: &str) -> String {
    esc(text).replace('"', "&quot;")
}

pub(super) fn rich(text: &str) -> String {
    text.split('`')
        .enumerate()
        .map(|(index, piece)| {
            if index % 2 == 1 {
                format!("<tspan class=\"lit\">{}</tspan>", esc(piece))
            } else {
                esc(piece)
            }
        })
        .collect()
}

pub(super) fn without_backticks(text: &str) -> String {
    text.replace('`', "")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RefText {
    pub(super) file_line: String,
    pub(super) type_line: String,
}

static PATH_AND_LINES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(.+?):(\d+(?:-\d+)?)$").expect("ref pattern compiles"));

pub(super) fn ref_texts(refs: &[String]) -> Vec<RefText> {
    refs.iter()
        .filter_map(|reference| {
            let found = PATH_AND_LINES.captures(reference.trim())?;
            let path = found.get(1)?.as_str();
            let lines = found.get(2)?.as_str();
            let file = path.rsplit('/').next().unwrap_or(path);
            Some(RefText {
                file_line: format!("{file}:{lines}"),
                type_line: format!("{}:{lines}", file.replace(".swift", "")),
            })
        })
        .collect()
}

pub(super) fn file_lines_joined(refs: &[RefText]) -> String {
    refs.iter()
        .map(|reference| reference.file_line.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}
