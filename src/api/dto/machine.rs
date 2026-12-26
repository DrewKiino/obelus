use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShownMachine {
    pub name: String,
    pub connected: bool,
    pub problem: Option<String>,
}
