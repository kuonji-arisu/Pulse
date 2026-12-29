pub mod dpi;
use crate::core::observation::{Clock, Observed};
use serde::Serialize;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Operation {
    InspectStages,
    SelectStage,
    SetDpi,
    #[cfg(test)]
    SetLight,
}
pub type Operations = &'static [Operation];

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize)]
pub struct EditMarks {
    pub dpi: Option<u64>,
}
impl EditMarks {
    pub fn merge(&mut self, newer: Self) -> bool {
        let previous = *self;
        if newer.dpi.is_some() {
            self.dpi = newer.dpi;
        }
        previous != *self
    }
}

#[derive(Default)]
pub struct Evidence {
    pub clock: Clock,
    pub available: Operations,
    pub dpi: Observed<dpi::Value>,
}
#[derive(Default)]
pub struct Observations(std::sync::Mutex<Evidence>);
impl Observations {
    pub fn lock(&self) -> std::sync::MutexGuard<'_, Evidence> {
        self.0.lock().unwrap()
    }
    pub fn sequence(&self) -> u64 {
        self.lock().clock.position()
    }
    #[cfg(test)]
    pub fn report(&self, reading: dpi::Reading) {
        let mut state = self.lock();
        let seq = state.clock.advance();
        state.dpi.record(seq, Some(dpi::Value::Active(reading)), 0);
    }
}
