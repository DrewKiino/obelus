use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use diff::FileChange;
use diff::review::FileDiff;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortError(pub String);

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PortError {}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Function {
    pub name: String,
    pub container: Option<String>,
    pub path: String,
    pub first_line: u32,
    pub last_line: u32,
    pub name_line: u32,
    pub name_column: u32,
}

impl Function {
    pub fn id(&self) -> String {
        format!("{}:{}:{}", self.path, self.first_line, self.name)
    }

    pub fn holder(&self) -> String {
        self.container.clone().unwrap_or_else(|| {
            self.path
                .rsplit('/')
                .next()
                .unwrap_or(&self.path)
                .to_string()
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub line: u32,
    pub column: u32,
    pub target: Function,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Place {
    pub path: String,
    pub line: u32,
    pub column: u32,
    pub inside: bool,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaceKind {
    Definition,
    Callers,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Places {
    pub kind: PlaceKind,
    pub places: Vec<Place>,
}

pub trait Language: Send {
    fn name(&self) -> &'static str;
    fn owns(&self, path: &str) -> bool;
    fn functions(&mut self, path: &str) -> Result<Vec<Function>, PortError>;
    fn calls(&mut self, function: &Function) -> Result<Vec<Call>, PortError>;
    fn places(&mut self, path: &str, line: u32, column: u32) -> Result<Places, PortError>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Liveness {
    Live { branch: String },
    Gone { reason: String },
}

pub trait Repo: Send + Sync {
    fn liveness(&self) -> Liveness;
    fn compared(&self) -> Result<String, PortError>;
    fn reading_folder(&self) -> Result<std::path::PathBuf, PortError>;
    fn changes(&self) -> Result<Vec<FileChange>, PortError>;
    fn older_lines(&self, path: &str) -> Result<Option<Vec<String>>, PortError>;
    fn folder_lines(&self, path: &str) -> Result<Option<Vec<String>>, PortError>;
    fn file_diff(&self, path: &str, context: u32) -> Result<FileDiff, PortError>;
    fn marks(&self) -> Result<Marks, PortError>;
    fn fixed_commits(&self) -> Option<String>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Marks {
    pub newer: Vec<String>,
    pub older: Vec<String>,
    pub skipped: Vec<String>,
    pub uncommitted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RefKind {
    Branch,
    Remote,
    Tag,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RefName {
    pub name: String,
    pub kind: RefKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoggedCommit {
    pub id: String,
    pub parents: Vec<String>,
    pub subject: String,
    pub author: String,
    pub time: i64,
    pub refs: Vec<RefName>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Logged {
    pub commits: Vec<LoggedCommit>,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub upstream: Option<String>,
}

pub trait Histories: Send + Sync {
    fn signature(&self, folder: &std::path::Path) -> Result<Vec<u8>, PortError>;
    fn logged(&self, folder: &std::path::Path) -> Result<Logged, PortError>;
}

pub trait Highlighter: Send + Sync {
    fn tokens(&self, path: &str, text: &str) -> diff::review::LineTokens;
}

pub trait Changes: Send + Sync {
    fn watch(
        &self,
        folder: &std::path::Path,
        changed: Box<dyn Fn() + Send + 'static>,
    ) -> Result<Box<dyn Send>, PortError>;
}

const HEAD: &str = "HEAD";
const UPSTREAM: &str = "@{upstream}";
const DEFAULT_BRANCH: &str = "origin/HEAD";

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CommitSeries {
    pub base: String,
    pub tip: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Series {
    pub base: String,
    #[serde(default)]
    pub tip: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RangeDiff {
    #[serde(default)]
    pub old: Option<CommitSeries>,
    pub new: Series,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum Comparison {
    #[default]
    OnlyUncommitted,
    OnlyUnpushed,
    AgainstRebase {
        #[serde(default)]
        onto: Option<String>,
    },
    RangeDiff(RangeDiff),
    AgainstBranch {
        #[serde(default)]
        a: Option<String>,
        b: String,
    },
    Commits {
        ids: Vec<String>,
        #[serde(default)]
        uncommitted: bool,
    },
}

impl Comparison {
    pub fn range_diff(&self) -> RangeDiff {
        let working_tree_from = |base: &str| Series {
            base: base.to_string(),
            tip: None,
        };
        match self {
            Comparison::OnlyUncommitted => RangeDiff {
                old: None,
                new: working_tree_from(HEAD),
            },
            Comparison::OnlyUnpushed => RangeDiff {
                old: None,
                new: working_tree_from(UPSTREAM),
            },
            Comparison::AgainstRebase { onto } => {
                let onto = onto.as_deref().unwrap_or(DEFAULT_BRANCH);
                RangeDiff {
                    old: Some(CommitSeries {
                        base: onto.to_string(),
                        tip: UPSTREAM.to_string(),
                    }),
                    new: working_tree_from(onto),
                }
            }
            Comparison::RangeDiff(range_diff) => range_diff.clone(),
            Comparison::AgainstBranch { a, b } => RangeDiff {
                old: None,
                new: Series {
                    base: b.clone(),
                    tip: a.clone(),
                },
            },
            Comparison::Commits { uncommitted, .. } => RangeDiff {
                old: None,
                new: Series {
                    base: HEAD.to_string(),
                    tip: (!uncommitted).then(|| HEAD.to_string()),
                },
            },
        }
    }

    pub fn picked(&self) -> Option<(&[String], bool)> {
        match self {
            Comparison::Commits { ids, uncommitted } => Some((ids, *uncommitted)),
            _ => None,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Comparison::OnlyUncommitted => "only uncommitted".to_string(),
            Comparison::OnlyUnpushed => "only unpushed".to_string(),
            Comparison::AgainstRebase { onto } => format!(
                "against rebase onto {}",
                onto.as_deref().unwrap_or(DEFAULT_BRANCH)
            ),
            Comparison::RangeDiff(_) => "range diff".to_string(),
            Comparison::AgainstBranch { a, b } => {
                format!("{} against {b}", a.as_deref().unwrap_or("the checkout"))
            }
            Comparison::Commits { ids, uncommitted } => {
                let commits = match ids.len() {
                    1 => "1 commit".to_string(),
                    count => format!("{count} commits"),
                };
                if *uncommitted {
                    format!("{commits} and uncommitted work")
                } else {
                    commits
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchRecord {
    pub id: String,
    pub folder: String,
    pub comparison: Comparison,
}

pub trait Store: Send + Sync {
    fn watches(&self) -> Result<Vec<WatchRecord>, PortError>;
    fn add(&self, folder: &str, comparison: &Comparison) -> Result<WatchRecord, PortError>;
    fn set_diff(&self, id: &str, comparison: &Comparison) -> Result<(), PortError>;
    fn remove(&self, id: &str) -> Result<(), PortError>;
}

pub trait Repos: Send + Sync {
    fn open(&self, folder: &std::path::Path, comparison: &Comparison) -> Box<dyn Repo>;
    fn remove_exports(&self, in_use: &[std::path::PathBuf]);
}

pub trait Languages: Send + Sync {
    fn for_folder(&self, folder: &std::path::Path, halt: &Halt) -> Vec<Box<dyn Language>>;
}

type Stop = Box<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Halting {
    halted: Mutex<bool>,
    stops: Mutex<Vec<Stop>>,
}

#[derive(Clone, Default)]
pub struct Halt(Arc<Halting>);

impl Halt {
    pub fn halted(&self) -> bool {
        *self.0.halted.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn on_halt(&self, stop: Stop) {
        let halted = self.0.halted.lock().unwrap_or_else(PoisonError::into_inner);
        if *halted {
            stop();
            return;
        }
        self.0
            .stops
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(stop);
    }

    pub fn halt(&self) {
        *self.0.halted.lock().unwrap_or_else(PoisonError::into_inner) = true;
        let stops =
            std::mem::take(&mut *self.0.stops.lock().unwrap_or_else(PoisonError::into_inner));
        for stop in stops {
            stop();
        }
    }
}
