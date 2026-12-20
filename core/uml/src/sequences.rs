use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sequences {
    pub compared: String,
    #[serde(default)]
    pub files: Vec<ChangedFile>,
    #[serde(default)]
    pub sequences: Vec<Sequence>,
    #[serde(default)]
    pub overview: Overview,
    #[serde(default)]
    pub components: Components,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeSet {
    pub compared: String,
    pub files: Vec<ChangedFile>,
    pub change_map: Components,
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
        let kept: std::collections::HashSet<&str> = self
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
pub struct ChangedFile {
    pub path: String,
    pub status: Status,
    pub added: usize,
    pub removed: usize,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_read: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub untracked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sequence {
    pub id: String,
    pub name: String,
    pub entry: String,
    #[serde(default)]
    pub added: bool,
    #[serde(default)]
    pub lifelines: Vec<Lifeline>,
    #[serde(default)]
    pub events: Vec<Event>,
    #[serde(default)]
    pub files: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lifeline {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub status: Status,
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
    External,
}

impl Status {
    pub fn is_change(self) -> bool {
        matches!(
            self,
            Status::New | Status::Changed | Status::Moved | Status::Removed
        )
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Event {
    Found {
        to: String,
        label: String,
        #[serde(default)]
        refs: Vec<String>,
        #[serde(default)]
        status: Status,
    },
    Call {
        from: String,
        to: String,
        label: String,
        #[serde(default)]
        refs: Vec<String>,
        #[serde(default)]
        status: Status,
        #[serde(default)]
        key: bool,
        #[serde(default)]
        via: Option<String>,
    },
    Return {
        from: String,
        to: String,
        label: String,
        #[serde(default)]
        refs: Vec<String>,
        #[serde(default)]
        status: Status,
    },
    #[serde(rename = "self")]
    SelfCall {
        on: String,
        label: String,
        #[serde(default)]
        refs: Vec<String>,
        #[serde(default)]
        status: Status,
        #[serde(default)]
        key: bool,
    },
    Note {
        on: String,
        text: String,
        #[serde(default)]
        refs: Vec<String>,
        #[serde(default)]
        status: Status,
    },
    Frame {
        operator: String,
        guard: String,
        from: String,
        to: String,
    },
    Else {
        guard: String,
    },
    End,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Overview {
    #[serde(default)]
    pub rows: Vec<OverviewRow>,
    #[serde(default)]
    pub links: Vec<OverviewLink>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OverviewRow {
    pub sequence: String,
    pub label: String,
    #[serde(default)]
    pub boxes: Vec<OverviewBox>,
    #[serde(default)]
    pub edges: Vec<OverviewEdge>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OverviewBox {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub key: bool,
    #[serde(default)]
    pub slot: Option<usize>,
}

impl OverviewBox {
    pub fn slot_at(&self, index_in_row: usize) -> usize {
        self.slot.unwrap_or(index_in_row)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeStyle {
    #[default]
    Plain,
    Key,
    Fallback,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OverviewEdge {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub style: EdgeStyle,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OverviewLink {
    pub from: Vec<String>,
    pub to: Vec<String>,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub style: EdgeStyle,
}

impl Sequences {
    pub fn single(&self, id: &str) -> Option<Sequences> {
        let sequence = self.sequences.iter().find(|sequence| sequence.id == id)?;
        Some(Sequences {
            compared: self.compared.clone(),
            files: self
                .files
                .iter()
                .filter(|file| sequence.files.contains(&file.path))
                .cloned()
                .collect(),
            sequences: vec![sequence.clone()],
            overview: Overview::default(),
            components: Components::default(),
        })
    }

    pub fn through_file(&self, path: &str) -> Sequences {
        let sequences: Vec<Sequence> = self
            .sequences
            .iter()
            .filter(|sequence| sequence.files.iter().any(|file| file == path))
            .cloned()
            .collect();
        let kept: Vec<&str> = sequences
            .iter()
            .map(|sequence| sequence.id.as_str())
            .collect();
        Sequences {
            compared: self.compared.clone(),
            files: self
                .files
                .iter()
                .filter(|file| file.path == path)
                .cloned()
                .collect(),
            overview: Overview {
                rows: self
                    .overview
                    .rows
                    .iter()
                    .filter(|row| kept.contains(&row.sequence.as_str()))
                    .cloned()
                    .collect(),
                links: Vec::new(),
            },
            sequences,
            components: Components::default(),
        }
    }

    pub fn overview_rows(&self) -> Vec<&OverviewRow> {
        let order: Vec<&str> = self.sequences.iter().map(|s| s.id.as_str()).collect();
        let drawn: Vec<&str> = self
            .sequences
            .iter()
            .filter(|s| !s.events.is_empty())
            .map(|s| s.id.as_str())
            .collect();
        let mut rows: Vec<&OverviewRow> = self
            .overview
            .rows
            .iter()
            .filter(|row| drawn.contains(&row.sequence.as_str()))
            .collect();
        rows.sort_by_key(|row| {
            order
                .iter()
                .position(|id| *id == row.sequence)
                .unwrap_or(order.len())
        });
        rows
    }
}
