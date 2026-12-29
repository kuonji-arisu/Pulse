use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    Inspect,
    Select { revision: String, index: u8 },
    Set { revision: String, value: u16 },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub dpi_revision: u64,
    pub revision: String,
    pub active: u8,
    pub stages: Vec<u16>,
    pub split: bool,
    pub max: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    pub profile: u8,
    pub stage: u8,
    pub axes: [u16; 2],
}

// Repeated reports are fresh evidence, but do not invalidate an unchanged editor.
#[derive(Default)]
pub struct Telemetry(std::sync::Mutex<Latest>);
#[derive(Default)]
pub struct Latest {
    pub sequence: u64,
    pub revision: u64,
    pub report_time: u64,
    pub reading: Option<Reading>,
}
impl Telemetry {
    pub fn lock(&self) -> std::sync::MutexGuard<'_, Latest> {
        self.0.lock().unwrap()
    }
    pub fn sequence(&self) -> u64 {
        self.lock().sequence
    }
}
impl Latest {
    pub fn record(&mut self, reading: Reading) -> u64 {
        self.sequence += 1;
        if self.reading != Some(reading) {
            self.revision += 1;
            self.reading = Some(reading);
        }
        self.revision
    }
    pub fn conflicts(&self, since: u64, expected: Reading) -> bool {
        self.sequence != since && self.reading != Some(expected)
    }
}
