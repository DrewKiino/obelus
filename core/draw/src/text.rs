use std::sync::LazyLock;

use ttf_parser::Face;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Weight {
    Regular,
    SemiBold,
    Bold,
}

pub struct FontFile {
    pub family: &'static str,
    pub css_weight: u16,
    pub bytes: &'static [u8],
}

pub const FONT_FILES: [FontFile; 6] = [
    FontFile {
        family: "Geist",
        css_weight: 400,
        bytes: include_bytes!("../assets/fonts/Geist-Regular.ttf"),
    },
    FontFile {
        family: "Geist",
        css_weight: 600,
        bytes: include_bytes!("../assets/fonts/Geist-SemiBold.ttf"),
    },
    FontFile {
        family: "Geist",
        css_weight: 700,
        bytes: include_bytes!("../assets/fonts/Geist-Bold.ttf"),
    },
    FontFile {
        family: "Geist Mono",
        css_weight: 400,
        bytes: include_bytes!("../assets/fonts/GeistMono-Regular.ttf"),
    },
    FontFile {
        family: "Geist Mono",
        css_weight: 600,
        bytes: include_bytes!("../assets/fonts/GeistMono-SemiBold.ttf"),
    },
    FontFile {
        family: "Geist Mono",
        css_weight: 700,
        bytes: include_bytes!("../assets/fonts/GeistMono-Bold.ttf"),
    },
];

pub(super) const SANS_FONT_FILES: usize = 3;

static SANS_FACES: LazyLock<Vec<Face<'static>>> = LazyLock::new(|| {
    FONT_FILES[..SANS_FONT_FILES]
        .iter()
        .map(|file| Face::parse(file.bytes, 0).expect("bundled Geist font parses"))
        .collect()
});

pub(super) fn sans_width(text: &str, size: f64, weight: Weight) -> f64 {
    let face = &SANS_FACES[weight as usize];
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

pub(super) fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(super) fn esc_attr(text: &str) -> String {
    esc(text).replace('"', "&quot;")
}
