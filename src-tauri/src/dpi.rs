use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    Inspect,
    Select { revision: String, index: u8 },
    Set { revision: String, value: u16 },
}

#[derive(Debug, Serialize)]
pub struct Settings {
    pub revision: String,
    pub active: u8,
    pub stages: Vec<u16>,
    pub split: bool,
    pub max: u16,
}
