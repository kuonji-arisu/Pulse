pub mod dpi;
pub mod lighting;
use crate::core::observation::{Clock, Observed};
use serde::Serialize;
use std::sync::{Arc, Mutex, Weak};

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Operation {
    InspectStages,
    SelectStage,
    SetDpi,
    SetLight,
}
pub type Operations = &'static [Operation];

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize)]
pub struct EditMarks {
    pub dpi: Option<u64>,
    pub lighting: Option<u64>,
}
impl EditMarks {
    pub fn merge(&mut self, newer: Self) -> bool {
        let previous = *self;
        if newer.dpi.is_some() {
            self.dpi = newer.dpi;
        }
        if newer.lighting.is_some() {
            self.lighting = newer.lighting;
        }
        previous != *self
    }
}

#[derive(Default)]
pub struct Evidence {
    pub clock: Clock,
    pub available: Operations,
    pub dpi: Observed<dpi::Value>,
    pub lighting: Observed<lighting::Lighting>,
    pub brightness: lighting::BrightnessMemory,
    grants: Weak<Grants>,
}
// Dispatch never takes the observation lock, which can span a bounded event send.
#[derive(Default)]
pub struct Grants(Mutex<Vec<(Operation, Arc<()>)>>);
impl Grants {
    pub fn lease(&self, operation: Operation) -> Weak<()> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .find(|(op, _)| *op == operation)
            .map(|(_, token)| Arc::downgrade(token))
            .unwrap_or_default()
    }
    fn update(&self, ops: Operations) {
        let mut tokens = self.0.lock().unwrap();
        tokens.retain(|(op, _)| ops.contains(op));
        for &op in ops {
            if !tokens.iter().any(|(o, _)| *o == op) {
                tokens.push((op, Arc::new(())))
            }
        }
    }
}
impl Evidence {
    pub fn set_available(&mut self, ops: Operations) {
        if self.available != ops {
            if let Some(grants) = self.grants.upgrade() {
                grants.update(ops)
            }
            self.available = ops;
        }
    }
}
#[derive(Default)]
pub struct Observations(std::sync::Mutex<Evidence>);
impl Observations {
    pub fn new(grants: &Arc<Grants>) -> Self {
        Self(Mutex::new(Evidence {
            grants: Arc::downgrade(grants),
            ..Default::default()
        }))
    }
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
