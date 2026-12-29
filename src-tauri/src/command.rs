//! Shared command transport. Only the adapter interprets device-specific parameters.
use crate::{
    core::{identity::DeviceId, state::DeviceUpdate, Capability},
    dpi,
    monitor::Event,
    State,
};
use serde::{Deserialize, Serialize};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Weak,
    },
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    content = "action",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum DeviceCommand {
    Dpi(dpi::Action),
}

impl DeviceCommand {
    pub fn supported_by(&self, capabilities: &[Capability]) -> bool {
        match self {
            Self::Dpi(_) => capabilities.contains(&Capability::Dpi {
                read: true,
                write: true,
            }),
        }
    }
}
#[derive(Debug, Serialize)]
#[serde(tag = "kind", content = "data", rename_all = "camelCase")]
pub enum Response {
    Dpi(dpi::Settings),
}

#[derive(Debug, Copy, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CommandError {
    Busy,
    Unavailable,
    Invalid,
    Conflict,
    Io,
    Timeout,
    Unconfirmed,
}

pub type Reply = Result<Response, CommandError>;

// A failed edit can still yield a reliable observation.
#[derive(Debug)]
pub struct Outcome {
    pub reply: Reply,
    pub sequence: u64,
    pub sampled_at: u64,
    pub observation: Option<DeviceUpdate>,
}
impl From<CommandError> for Outcome {
    fn from(error: CommandError) -> Self {
        Self {
            reply: Err(error),
            sequence: 0,
            sampled_at: 0,
            observation: None,
        }
    }
}

pub type Handler = fn(&hidapi::HidApi, &hidapi::DeviceInfo, DeviceCommand, &Guard) -> Outcome;
pub type Sender = oneshot::Sender<Reply>;
pub struct Request {
    pub command: DeviceCommand,
    pub reply: Sender,
    pub deadline: Instant,
    pub started: Arc<AtomicBool>,
}
impl Request {
    pub fn new(command: DeviceCommand) -> (Self, oneshot::Receiver<Reply>) {
        let (reply, rx) = oneshot::channel();
        (
            Self {
                command,
                reply,
                deadline: Instant::now() + Duration::from_secs(10),
                started: Arc::default(),
            },
            rx,
        )
    }
}

pub struct Guard<'a> {
    pub telemetry: &'a dpi::Telemetry,
    pub lease: Weak<()>,
    pub deadline: Instant,
    pub started: &'a AtomicBool,
    pub caller: &'a Sender,
}
impl Guard<'_> {
    pub fn check(&self) -> Result<(), CommandError> {
        // Closing the UI does not interrupt an edit between two axis writes.
        if self.lease.upgrade().is_none()
            || (self.caller.is_closed() && !self.started.load(Ordering::Acquire))
        {
            return Err(CommandError::Unavailable);
        }
        if Instant::now() >= self.deadline {
            return Err(CommandError::Timeout);
        }
        Ok(())
    }
    pub fn before_write(&self) -> Result<(), CommandError> {
        self.check()?;
        self.started.store(true, Ordering::Release);
        Ok(())
    }
}

#[tauri::command]
pub async fn device_command(
    state: tauri::State<'_, State>,
    id: String,
    generation: u64,
    command: DeviceCommand,
) -> Reply {
    use std::sync::mpsc::TrySendError;
    let (request, rx) = Request::new(command);
    let deadline = request.deadline;
    let started = request.started.clone();
    state
        .tx
        .try_send(Event::Command(DeviceId(id), generation, request))
        .map_err(|e| match e {
            TrySendError::Full(_) => CommandError::Busy,
            TrySendError::Disconnected(_) => CommandError::Unavailable,
        })?;
    match tokio::time::timeout_at(deadline.into(), rx).await {
        Ok(Ok(result)) => result,
        _ if started.load(Ordering::Acquire) => Err(CommandError::Unconfirmed),
        Err(_) => Err(CommandError::Timeout),
        _ => Err(CommandError::Unavailable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ipc_contract() {
        let command: DeviceCommand = serde_json::from_str(
            r#"{"kind":"dpi","action":{"kind":"select","revision":"abc","index":2}}"#,
        )
        .unwrap();
        assert!(matches!(
            command,
            DeviceCommand::Dpi(dpi::Action::Select { index: 2, .. })
        ));
        assert!(serde_json::from_str::<DeviceCommand>(
            r#"{"kind":"dpi","action":{"kind":"set","revision":"abc","value":800,"address":9}}"#
        )
        .is_err());
        assert_eq!(
            serde_json::to_value(CommandError::Unconfirmed).unwrap(),
            "unconfirmed"
        );
    }
    #[test]
    fn deadline_and_disconnect_stop_new_writes_even_after_an_edit_started() {
        let lease = Arc::new(());
        let (request, rx) = Request::new(DeviceCommand::Dpi(dpi::Action::Inspect));
        let mut guard = Guard {
            telemetry: &Default::default(),
            lease: Arc::downgrade(&lease),
            caller: &request.reply,
            started: &request.started,
            deadline: request.deadline,
        };
        guard.before_write().unwrap();
        drop(rx);
        assert!(guard.check().is_ok());
        guard.deadline = Instant::now();
        assert_eq!(guard.before_write(), Err(CommandError::Timeout));
        drop(lease);
        assert_eq!(guard.before_write(), Err(CommandError::Unavailable));
    }

    #[test]
    fn closed_caller_cancels_before_first_write() {
        let lease = Arc::new(());
        let (request, rx) = Request::new(DeviceCommand::Dpi(dpi::Action::Inspect));
        let guard = Guard {
            telemetry: &Default::default(),
            lease: Arc::downgrade(&lease),
            caller: &request.reply,
            started: &request.started,
            deadline: request.deadline,
        };
        drop(rx);
        assert_eq!(guard.before_write(), Err(CommandError::Unavailable));
        assert!(!request.started.load(Ordering::Acquire));
    }
}
