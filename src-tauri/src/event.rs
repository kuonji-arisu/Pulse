use crate::{
    command,
    core::{
        identity::{Binding, DeviceId},
        state::{Connection, DeviceUpdate},
    },
};
use std::time::Instant;
pub enum Event {
    Command(DeviceId, u64, command::Request),
    Completed(
        Binding,
        std::sync::Weak<()>,
        command::Outcome,
        command::Sender,
        bool,
    ),
    Acknowledge(u64),
    Topology,
    PreferencesChanged,
    Removed(String, Instant),
    Refresh(tokio::sync::oneshot::Sender<bool>),
    Sample(Binding, DeviceUpdate, u64),
    Status(Binding, Connection),
}
