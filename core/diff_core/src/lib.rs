pub mod diff;
pub mod draw;
pub mod interpret;
pub mod sequences;
pub mod words;

use std::fmt;
use std::path::Path;

pub use draw::Fonts;
pub use interpret::DEFAULT_MODEL;
pub use sequences::Sequences;

#[derive(Debug)]
pub enum Error {
    Git(String),
    Claude(String),
    Answer(String),
    Io(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Git(message) => write!(f, "git: {message}"),
            Error::Claude(message) => write!(f, "claude: {message}"),
            Error::Answer(message) => write!(f, "answer: {message}"),
            Error::Io(message) => write!(f, "io: {message}"),
        }
    }
}

impl std::error::Error for Error {}

pub struct Range<'a> {
    pub repo: &'a Path,
    pub base: &'a str,
    pub head: &'a str,
    pub exclude: &'a [String],
}

pub fn sequences(range: &Range<'_>, model: &str) -> Result<Sequences, Error> {
    let read = diff::read(range.repo, range.base, range.head, range.exclude)?;
    interpret::sequences(range.repo, &read, model)
}

pub fn svg(sequences: &Sequences, fonts: Fonts) -> String {
    draw::svg(sequences, fonts)
}

pub fn problems(sequences: &Sequences) -> Vec<String> {
    let check = words::check(sequences);
    let mut problems: Vec<String> = check
        .flagged
        .iter()
        .map(|flagged| {
            format!(
                "words: {} {}: {}{}",
                flagged.owner,
                flagged.field,
                flagged.words.join(", "),
                if flagged.over_20 {
                    " (over 20 words)"
                } else {
                    ""
                }
            )
        })
        .collect();
    problems.extend(
        draw::problems(sequences)
            .into_iter()
            .map(|problem| format!("draw: {problem}")),
    );
    problems
}
