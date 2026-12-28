pub mod identity;
pub mod state;
use identity::{Binding, DeviceId, Route};
use serde::Serialize;
use state::{Changes, Connection, DeviceUpdate, Samples};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChargingSupport {
    Unknown,
    Unsupported,
    Supported,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Capability {
    Battery {
        read: bool,
        charging: ChargingSupport,
    },
    Dpi {
        read: bool,
        write: bool,
    },
}

#[derive(Debug, Copy, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub model: &'static str,
    pub name: &'static str,
    pub manufacturer: &'static str,
    pub kind: &'static str,
    pub capabilities: &'static [Capability],
    pub poll_seconds: Option<u64>,
    pub freshness_seconds: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Device {
    pub id: DeviceId,
    #[serde(flatten)]
    pub profile: Profile,
    pub samples: Samples,
    pub connection: Connection,
    pub link: &'static str,
}

struct Source {
    binding: Binding,
    device: Device,
}
#[derive(Default)]
pub struct Registry {
    generation: u64,
    sources: Vec<Source>,
}
pub struct Commit {
    pub id: DeviceId,
    pub changes: Changes,
    connection_changed: bool,
    freshness_restored: bool,
}

impl Commit {
    pub fn changed(&self) -> bool {
        self.connection_changed || self.changes != Changes::default()
    }

    pub fn requires_snapshot(&self) -> bool {
        self.changed() || self.freshness_restored
    }
}
impl Registry {
    pub fn bind(&mut self, route: Route, profile: Profile, verified: Option<&str>) -> Binding {
        self.generation += 1;
        let binding = Binding {
            route,
            generation: self.generation,
        };
        self.sources.retain(|s| s.binding.route != route);
        let id = binding.device_id(profile.model, verified);
        self.sources.push(Source {
            binding,
            device: Device {
                id,
                profile,
                connection: Connection::Waiting,
                samples: Samples::default(),
                link: "",
            },
        });
        binding
    }
    pub fn remove(&mut self, binding: Binding) -> bool {
        let before = self.sources.len();
        self.sources.retain(|s| s.binding != binding);
        before != self.sources.len()
    }
    pub fn status(&mut self, binding: Binding, status: Connection) -> bool {
        let Some(s) = self.sources.iter_mut().find(|s| s.binding == binding) else {
            return false;
        };
        if s.device.connection == status {
            return false;
        }
        s.device.connection = status;
        true
    }
    // Use one coherent source per logical device. Prefer a reporting path, then the newest binding.
    fn active(&self, id: &DeviceId) -> Option<&Source> {
        self.sources
            .iter()
            .filter(|s| s.device.id == *id)
            .max_by_key(|s| {
                (
                    s.device.connection == Connection::Reporting,
                    s.binding.generation,
                )
            })
    }
    pub fn commit(&mut self, binding: Binding, u: DeviceUpdate, time: u64) -> Option<Commit> {
        let source = self.sources.iter_mut().find(|s| s.binding == binding)?;
        let d = &mut source.device;
        let old = (d.samples, d.connection, d.link);
        let changes = d.samples.apply(u, time);
        d.connection = Connection::Reporting;
        if let Some(link) = u.link {
            d.link = link;
        }
        if old == (d.samples, d.connection, d.link) {
            return None;
        }
        let event = Commit {
            id: d.id.clone(),
            changes,
            connection_changed: old.1 != d.connection || old.2 != d.link,
            freshness_restored: d
                .samples
                .recovered_since(&old.0, d.profile.freshness_seconds),
        };
        (self.active(&event.id)?.binding == binding).then_some(event)
    }
    pub fn snapshot(&self) -> Vec<Device> {
        let mut result: Vec<_> = self
            .sources
            .iter()
            .filter(|s| {
                self.active(&s.device.id)
                    .is_some_and(|a| a.binding == s.binding)
            })
            .map(|s| s.device.clone())
            .collect();
        result.sort_by_key(|d| (d.profile.poll_seconds.is_some(), d.profile.name));
        result
    }
}
