use std::sync::Arc;

use serde_json::Value;
use uml::PortError;

use crate::api::dto::protocol::{
    LIST_WATCHES, READ_CHANGES, SET_DIFF, START_WATCHING, STOP_WATCHING,
};
use crate::domain::ports::Comparison;
use crate::domain::settings;
use crate::infra::settings::SqliteSettings;
use crate::service::watch_service::Watching;

pub const READ_DIFF: &str = "diff";
pub const READ_PLACES: &str = "places";
pub const READ_FILE: &str = "file";
pub const DRAW_CHANGE_MAP: &str = "change_map";
pub const READ_HISTORY: &str = "history";
pub const READ_MARKS: &str = "marks";
pub const READ_SETTINGS: &str = "settings";
pub const SET_SETTING: &str = "set_setting";
const HISTORY_PAGE: usize = 200;

#[derive(Clone)]
pub struct Engine {
    pub watching: Watching,
    pub settings: Arc<SqliteSettings>,
}

fn text_argument<'a>(arguments: &'a Value, name: &str) -> Result<&'a str, String> {
    arguments[name]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("{name} is required"))
}

fn count_argument<T: TryFrom<u64>>(arguments: &Value, name: &str) -> Option<T> {
    let count = match &arguments[name] {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    };
    count.and_then(|count| T::try_from(count).ok())
}

fn required_count<T: TryFrom<u64>>(arguments: &Value, name: &str) -> Result<T, String> {
    count_argument(arguments, name).ok_or_else(|| format!("{name} is required"))
}

fn comparison_argument(arguments: &Value) -> Result<Comparison, String> {
    let comparison = match &arguments["comparison"] {
        Value::String(text) => serde_json::from_str(text),
        other => serde_json::from_value(other.clone()),
    };
    comparison.map_err(|error| format!("comparison: {error}"))
}

fn json_text<T: serde::Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string_pretty(value).map_err(|error| error.to_string())
}

fn port(result: Result<String, PortError>) -> Result<String, String> {
    result.map_err(|error| error.0)
}

impl Engine {
    pub fn answer(&self, command: &str, arguments: &Value) -> Result<String, String> {
        let watching = &self.watching;
        match command {
            START_WATCHING => {
                let comparison = match arguments.get("comparison") {
                    None | Some(Value::Null) => Comparison::default(),
                    Some(_) => comparison_argument(arguments)?,
                };
                let started = watching
                    .start(text_argument(arguments, "folder")?, &comparison)
                    .map_err(|error| error.0)?;
                json_text(&started)
            }
            SET_DIFF => {
                let started = watching
                    .set_diff(
                        text_argument(arguments, "id")?,
                        &comparison_argument(arguments)?,
                    )
                    .map_err(|error| error.0)?;
                json_text(&started)
            }
            STOP_WATCHING => {
                let id = text_argument(arguments, "id")?;
                watching.stop(id).map_err(|error| error.0)?;
                Ok(format!("watch {id} stopped"))
            }
            READ_CHANGES => port(watching.read_changes(text_argument(arguments, "id")?)),
            LIST_WATCHES => json_text(&watching.shown()),
            READ_DIFF => port(watching.diff(
                text_argument(arguments, "id")?,
                text_argument(arguments, "file")?,
            )),
            READ_PLACES => port(watching.places(
                text_argument(arguments, "id")?,
                text_argument(arguments, "file")?,
                required_count(arguments, "line")?,
                required_count(arguments, "column")?,
            )),
            READ_FILE => port(watching.file(
                text_argument(arguments, "id")?,
                text_argument(arguments, "file")?,
            )),
            DRAW_CHANGE_MAP => port(watching.change_map(
                text_argument(arguments, "id")?,
                arguments["boxes"].as_str() == Some(settings::CHANGED_BOXES),
            )),
            READ_HISTORY => port(watching.history(
                text_argument(arguments, "id")?,
                count_argument(arguments, "from").unwrap_or(0),
                count_argument(arguments, "count").unwrap_or(HISTORY_PAGE),
            )),
            READ_MARKS => port(watching.marks(text_argument(arguments, "id")?)),
            READ_SETTINGS => {
                let all = self.settings.all().map_err(|error| error.0)?;
                json_text(&all)
            }
            SET_SETTING => {
                let key = text_argument(arguments, "key")?;
                let value = text_argument(arguments, "value")?;
                if !settings::accepts(key, value) {
                    return Err("obelus has no such setting".to_string());
                }
                self.settings.set(key, value).map_err(|error| error.0)?;
                Ok(String::new())
            }
            other => Err(format!("obelus has no tool named {other}")),
        }
    }
}
