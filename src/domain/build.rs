use diff_core::Sequences;
use serde::Serialize;

#[derive(Clone)]
pub struct Built {
    pub sequences: Sequences,
    pub json: String,
    pub drawn_files: Vec<DrawnFile>,
    pub not_read: Vec<NotRead>,
}

#[derive(Clone, Serialize)]
pub struct NotRead {
    pub path: String,
    pub reason: String,
}

fn not_read(sequences: &Sequences) -> Vec<NotRead> {
    sequences
        .files
        .iter()
        .filter_map(|file| {
            file.not_read.as_ref().map(|reason| NotRead {
                path: file.path.clone(),
                reason: reason.clone(),
            })
        })
        .collect()
}

#[derive(Clone, Serialize)]
pub struct Graph {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Serialize)]
pub struct DrawnFile {
    pub path: String,
    pub graphs: Vec<Graph>,
}

fn drawn_files(sequences: &Sequences) -> Vec<DrawnFile> {
    let drawn_in_order: Vec<_> = sequences
        .sequences
        .iter()
        .filter(|sequence| sequence.added)
        .chain(
            sequences
                .sequences
                .iter()
                .filter(|sequence| !sequence.added),
        )
        .filter(|sequence| !sequence.events.is_empty())
        .collect();
    sequences
        .files
        .iter()
        .map(|file| DrawnFile {
            path: file.path.clone(),
            graphs: drawn_in_order
                .iter()
                .filter(|sequence| sequence.files.contains(&file.path))
                .map(|sequence| Graph {
                    id: sequence.id.clone(),
                    name: sequence.name.clone(),
                })
                .collect(),
        })
        .filter(|file| !file.graphs.is_empty())
        .collect()
}

impl Built {
    pub fn of(sequences: Sequences) -> Result<Built, String> {
        let json = serde_json::to_string_pretty(&sequences).map_err(|error| error.to_string())?;
        Ok(Built {
            drawn_files: drawn_files(&sequences),
            not_read: not_read(&sequences),
            json,
            sequences,
        })
    }
}
