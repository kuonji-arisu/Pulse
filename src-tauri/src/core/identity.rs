use serde::Serialize;
use std::hash::{DefaultHasher, Hash, Hasher};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct DeviceId(pub String);
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EndpointId(u64);
impl EndpointId {
    pub fn from_path(path: &[u8]) -> Self {
        let mut hash = DefaultHasher::new();
        path.hash(&mut hash);
        Self(hash.finish())
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Route {
    pub endpoint: EndpointId,
    pub address: Option<u8>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    pub route: Route,
    pub generation: u64,
}

impl Binding {
    // Only a verified peripheral identifier can cross endpoints. Never use the receiver serial.
    pub fn device_id(self, model: &str, verified: Option<&str>) -> DeviceId {
        let path = self.route.endpoint.0;
        let id = match (
            verified.filter(|v| !v.trim().is_empty()),
            self.route.address,
        ) {
            (Some(key), _) => format!("verified:{key}"),
            // A reused slot is not evidence of identity.
            (None, Some(slot)) => format!("temporary:{path:x}:{slot}:{}", self.generation),
            // Preserve existing direct-interface lookup keys.
            (None, None) => format!("{model}-{path:016x}"),
        };
        DeviceId(id)
    }
}
