use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sequences {
    #[serde(default)]
    pub sequences: Vec<Sequence>,
    #[serde(default)]
    pub contracts: Vec<Contract>,
    #[serde(default)]
    pub shared_values: Vec<SharedValue>,
    #[serde(default)]
    pub held_values: Vec<HeldValue>,
    #[serde(default)]
    pub primary_line: Option<PrimaryLine>,
    #[serde(default)]
    pub overview: Overview,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sequence {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub added: bool,
    #[serde(default)]
    pub keeps: Option<bool>,
    #[serde(default)]
    pub trigger: String,
    #[serde(default)]
    pub end: String,
    #[serde(default)]
    pub starts: String,
    #[serde(default)]
    pub does: Vec<String>,
    #[serde(default)]
    pub lifelines: Vec<Lifeline>,
    #[serde(default)]
    pub events: Vec<Event>,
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
pub struct Contract {
    pub name: String,
    #[serde(default)]
    pub holds: String,
    #[serde(default)]
    pub shape: ContractShape,
    #[serde(default)]
    pub parts: Vec<Part>,
    #[serde(default)]
    pub overhead: Option<Overhead>,
    #[serde(default)]
    pub intro: Vec<String>,
    #[serde(default)]
    pub lanes: Vec<Lane>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContractShape {
    #[default]
    Text,
    Record,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub role: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Overhead {
    pub from: String,
    pub to: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lane {
    pub title: String,
    #[serde(default)]
    pub by: Option<String>,
    #[serde(default)]
    pub rows: Vec<Vec<Cell>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    pub from: String,
    pub to: String,
    pub action: String,
    #[serde(default)]
    pub refs: Vec<String>,
    #[serde(default)]
    pub align: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SharedValue {
    pub name: String,
    #[serde(default)]
    pub phrase: String,
    #[serde(default)]
    pub written_by: String,
    #[serde(default)]
    pub read_by: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HeldValue {
    pub name: String,
    #[serde(default)]
    pub held_by: String,
    #[serde(default)]
    pub until: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PrimaryLine {
    pub does: String,
    #[serde(rename = "ref")]
    pub reference: String,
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

impl Sequence {
    pub fn keeps_a_value(&self) -> bool {
        self.keeps.unwrap_or(!self.added)
    }
}

fn with_capital(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

impl Contract {
    pub fn heading(&self) -> String {
        if self.holds.is_empty() {
            format!("The {}, part by part", self.name)
        } else {
            format!(
                "{} ({}), part by part",
                with_capital(&self.holds),
                self.name
            )
        }
    }
}

impl Sequences {
    pub fn sequence_name(&self, id: &str) -> Option<&str> {
        self.sequences
            .iter()
            .find(|sequence| sequence.id == id)
            .map(|sequence| sequence.name.as_str())
            .filter(|name| !name.is_empty())
    }

    pub fn lane_sequence(&self, lane: &Lane) -> Option<&str> {
        self.sequence_name(lane.by.as_deref()?)
    }

    fn sequence_order(&self) -> Vec<&str> {
        let mut order: Vec<&str> = Vec::new();
        for value in &self.shared_values {
            let writer = value.written_by.as_str();
            if order.contains(&writer) {
                continue;
            }
            let readers: Vec<&str> = self
                .sequences
                .iter()
                .map(|sequence| sequence.id.as_str())
                .filter(|id| *id != writer && !order.contains(id))
                .filter(|id| {
                    self.shared_values.iter().any(|shared| {
                        shared.written_by == writer && shared.read_by.iter().any(|r| r == id)
                    })
                })
                .collect();
            let half = readers.len().div_ceil(2);
            order.extend(&readers[..half]);
            order.push(writer);
            order.extend(&readers[half..]);
        }
        for sequence in &self.sequences {
            if !order.contains(&sequence.id.as_str()) {
                order.push(&sequence.id);
            }
        }
        order
    }

    pub fn overview_rows(&self) -> Vec<&OverviewRow> {
        let order = self.sequence_order();
        let mut rows: Vec<&OverviewRow> = self.overview.rows.iter().collect();
        rows.sort_by_key(|row| {
            order
                .iter()
                .position(|id| *id == row.sequence)
                .unwrap_or(order.len())
        });
        rows
    }
}
