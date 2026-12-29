pub mod dpi;
pub mod lighting;
use crate::core::observation::{Clock, Observed};
use serde::Serialize;
use std::sync::{Arc, Mutex, Weak};

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize)]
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
// Shared only by requests and newly issued grants.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub struct AuthorizationOrder(u64);
impl AuthorizationOrder {
    pub fn next() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}
struct Grant {
    since: AuthorizationOrder,
    token: Arc<()>,
}
// Dispatch never takes the observation lock, which can span a bounded event send.
#[derive(Default)]
pub struct Grants(Mutex<std::collections::HashMap<Operation, Grant>>);
impl Grants {
    pub fn lease(&self, operation: Operation, submitted: AuthorizationOrder) -> Weak<()> {
        self.0
            .lock()
            .unwrap()
            .get(&operation)
            .filter(|g| g.since < submitted)
            .map(|g| Arc::downgrade(&g.token))
            .unwrap_or_default()
    }
    fn update(&self, ops: Operations) {
        let mut grants = self.0.lock().unwrap();
        grants.retain(|op, _| ops.contains(op));
        for &op in ops {
            grants.entry(op).or_insert_with(|| Grant {
                since: AuthorizationOrder::next(),
                token: Arc::new(()),
            });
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
