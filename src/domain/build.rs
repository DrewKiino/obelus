use serde::{Deserialize, Serialize};
use uml::ChangeSet;

#[derive(Clone)]
pub struct Built {
    pub change_set: ChangeSet,
    pub json: String,
    pub not_read: Vec<NotRead>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NotRead {
    pub path: String,
    pub reason: String,
}

fn not_read(change_set: &ChangeSet) -> Vec<NotRead> {
    change_set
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

impl Built {
    pub fn of(change_set: ChangeSet) -> Result<Built, String> {
        let json = serde_json::to_string_pretty(&change_set).map_err(|error| error.to_string())?;
        Ok(Built {
            not_read: not_read(&change_set),
            json,
            change_set,
        })
    }
}
