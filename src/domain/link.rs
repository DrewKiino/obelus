use std::io::{BufRead, Write};

use serde::{Deserialize, Serialize};
use uml::PortError;

const TAB_SEPARATOR: char = '/';

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RemoteId {
    pub machine: String,
    pub id: String,
}

impl RemoteId {
    pub fn parsed(text: &str) -> Option<RemoteId> {
        let (machine, id) = text.rsplit_once(TAB_SEPARATOR)?;
        (!machine.is_empty() && !id.is_empty()).then(|| RemoteId {
            machine: machine.to_string(),
            id: id.to_string(),
        })
    }

    pub fn text(&self) -> String {
        format!("{}{TAB_SEPARATOR}{}", self.machine, self.id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StreamState {
    Live,
    Reconnecting,
    Ended,
}

pub struct Wire {
    pub reader: Box<dyn BufRead + Send>,
    pub writer: Box<dyn Write + Send>,
    pub close: Box<dyn Fn() + Send + Sync>,
    pub problem: Box<dyn Fn() -> Option<String> + Send + Sync>,
}

pub trait Dialer: Send + Sync {
    fn dial(&self, target: &str) -> Result<Wire, PortError>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedMachine {
    pub name: String,
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedTab {
    pub remote: RemoteId,
    pub folder: String,
    pub branch: String,
}

pub trait LinkStore: Send + Sync {
    fn machines(&self) -> Result<Vec<SavedMachine>, PortError>;
    fn save_machine(&self, machine: &SavedMachine) -> Result<(), PortError>;
    fn remove_machine(&self, name: &str) -> Result<(), PortError>;
    fn tabs(&self) -> Result<Vec<SavedTab>, PortError>;
    fn save_tab(&self, tab: &SavedTab) -> Result<(), PortError>;
    fn remove_tab(&self, remote: &RemoteId) -> Result<(), PortError>;
}

pub fn machine_name(target: &str) -> Result<String, String> {
    let host = target.rsplit_once('@').map_or(target, |(_, host)| host);
    let name = host.split('.').next().unwrap_or_default().to_lowercase();
    let plain = |character: char| character.is_ascii_alphanumeric() || "-_.@".contains(character);
    if name.is_empty() || target.starts_with('-') || !target.chars().all(plain) {
        return Err(format!("{target} is not a machine name"));
    }
    Ok(name)
}
