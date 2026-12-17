pub mod diff;
pub mod draw;
pub mod graph;
pub mod ports;
pub mod review;
pub mod sequences;

pub use draw::{Fonts, font_faces_css};
pub use graph::build;
pub use ports::{
    Call, Changes, Function, Highlighter, Language, Languages, Liveness, Place, PlaceKind, Places,
    PortError, Repo, Repos, Store, WatchRecord,
};
pub use sequences::Sequences;

pub fn svg(sequences: &Sequences, fonts: Fonts) -> String {
    draw::svg(sequences, fonts)
}

pub fn components_svg(sequences: &Sequences, fonts: Fonts) -> String {
    draw::components_svg(sequences, fonts)
}

pub fn problems(sequences: &Sequences) -> Vec<String> {
    draw::problems(sequences)
}
