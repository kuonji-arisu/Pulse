use crate::features::{dpi, EditMarks};
use serde::Serialize;

#[derive(Debug, Copy, Clone, PartialEq, Serialize)]
pub struct Sample<T> {
    pub value: T,
    pub time: u64,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub enum Patch<T> {
    #[default]
    Omitted,
    Set(T),
    Clear,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub enum Change {
    #[default]
    Unchanged,
    First,
    Changed,
    Invalidated,
}
impl<T: Copy + PartialEq> Patch<T> {
    fn map<U>(self, f: impl FnOnce(T) -> U) -> Patch<U> {
        match self {
            Self::Omitted => Patch::Omitted,
            Self::Set(v) => Patch::Set(f(v)),
            Self::Clear => Patch::Clear,
        }
    }
    fn apply(self, target: &mut Option<Sample<T>>, time: u64) -> Change {
        match self {
            Self::Omitted => Change::Unchanged,
            Self::Clear => {
                if target.take().is_some() {
                    Change::Invalidated
                } else {
                    Change::Unchanged
                }
            }
            Self::Set(value) => match target.replace(Sample { value, time }) {
                None => Change::First,
                Some(old) if old.value == value => Change::Unchanged,
                _ => Change::Changed,
            },
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct DeviceUpdate {
    pub available: Option<crate::features::Operations>,
    pub level: Patch<u8>,
    pub charging: Patch<bool>,
    pub dpi: Patch<dpi::Value>,
    pub edits: EditMarks,
    pub polling_rate: Patch<u16>,
    pub link: Option<&'static str>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Samples {
    pub level: Option<Sample<u8>>,
    pub charging: Option<Sample<bool>>,
    pub dpi: Option<Sample<u16>>,
    pub polling_rate: Option<Sample<u16>>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Changes {
    pub level: Change,
    pub charging: Change,
    pub dpi: Change,
    pub polling_rate: Change,
}

impl Samples {
    pub fn recovered_since(&self, old: &Self, ttl: u64) -> bool {
        fn recovered<T>(old: &Option<Sample<T>>, new: &Option<Sample<T>>, ttl: u64) -> bool {
            matches!((old, new), (Some(a), Some(b)) if a.time.abs_diff(b.time) > ttl)
        }
        recovered(&old.level, &self.level, ttl)
            || recovered(&old.charging, &self.charging, ttl)
            || recovered(&old.dpi, &self.dpi, ttl)
            || recovered(&old.polling_rate, &self.polling_rate, ttl)
    }

    pub fn apply(&mut self, u: DeviceUpdate, time: u64) -> Changes {
        Changes {
            level: u.level.apply(&mut self.level, time),
            charging: u.charging.apply(&mut self.charging, time),
            dpi: u.dpi.map(dpi::Value::summary).apply(&mut self.dpi, time),
            polling_rate: u.polling_rate.apply(&mut self.polling_rate, time),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Connection {
    Waiting,
    Reporting,
    Busy,
    Reconnecting,
    Timeout,
}

// An explicitly reported nullable field differs from an omitted field.
impl<T> From<Option<T>> for Patch<T> {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Clear, Self::Set)
    }
}

impl DeviceUpdate {
    pub fn accept(&mut self, evidence: &mut crate::features::Evidence, time: u64) {
        let seq = evidence.clock.advance();
        if let Some(operations) = self.available {
            evidence.available = operations;
        }
        if self.dpi != Patch::Omitted {
            let value = match self.dpi {
                Patch::Set(v) => Some(v),
                _ => None,
            };
            evidence.dpi.record(seq, value, time);
            self.edits.dpi = Some(evidence.dpi.changed_seq);
        }
    }
}
