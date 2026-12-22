use indexmap::IndexSet;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeSet {
    pub compared: String,
    pub files: Vec<ChangedFile>,
    pub change_map: Components,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChangedFile {
    pub path: String,
    pub status: Status,
    pub added: usize,
    pub removed: usize,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_read: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renamed_from: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub untracked: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    New,
    Changed,
    Moved,
    Removed,
    #[default]
    Same,
}

impl Status {
    pub fn is_change(self) -> bool {
        self != Status::Same
    }

    pub(crate) fn combined(statuses: &[Status]) -> Status {
        match statuses {
            [] => Status::Same,
            [first, rest @ ..] if rest.iter().all(|status| status == first) => *first,
            _ => Status::Changed,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Component {
    pub folder: String,
    pub status: Status,
    pub changed: usize,
    #[serde(default)]
    pub lines: usize,
    #[serde(default)]
    pub added: usize,
    #[serde(default)]
    pub removed: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Uses {
    pub from: String,
    pub to: String,
    pub status: Status,
    pub calls: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Components {
    #[serde(default)]
    pub boxes: Vec<Component>,
    #[serde(default)]
    pub uses: Vec<Uses>,
}

impl Components {
    pub fn changed_only(&self) -> Components {
        let kept: IndexSet<&str> = self
            .boxes
            .iter()
            .filter(|component| component.status.is_change())
            .map(|component| component.folder.as_str())
            .collect();
        Components {
            boxes: self
                .boxes
                .iter()
                .filter(|component| kept.contains(component.folder.as_str()))
                .cloned()
                .collect(),
            uses: self
                .uses
                .iter()
                .filter(|uses| kept.contains(uses.from.as_str()) && kept.contains(uses.to.as_str()))
                .cloned()
                .collect(),
        }
    }

    pub fn with_changed_calls_only(&self) -> Components {
        Components {
            boxes: self.boxes.clone(),
            uses: self
                .uses
                .iter()
                .filter(|uses| uses.status.is_change())
                .cloned()
                .collect(),
        }
    }
}
