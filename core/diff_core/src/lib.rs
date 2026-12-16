pub mod diff;
pub mod draw;
pub mod graph;
pub mod ports;
pub mod sequences;

pub use draw::Fonts;
pub use graph::build;
pub use ports::{Call, Changes, Function, Language, Liveness, PortError, Repo, Store, WatchRecord};
pub use sequences::Sequences;

pub fn svg(sequences: &Sequences, fonts: Fonts) -> String {
    draw::svg(sequences, fonts)
}

pub fn problems(sequences: &Sequences) -> Vec<String> {
    draw::problems(sequences)
}
