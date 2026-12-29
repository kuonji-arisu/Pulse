//! Shared command transport. Only the adapter interprets device-specific parameters.
use crate::{
    core::state::DeviceUpdate,
    features::{dpi, AuthorizationOrder, Evidence},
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
    SetLight(crate::features::lighting::Toggle),
}

impl DeviceCommand {
    pub fn operation(&self) -> crate::features::Operation {
        match self {
            Self::Dpi(action) => action.operation(),
            Self::SetLight(_) => crate::features::Operation::SetLight,
        }
    }
    pub fn valid(&self) -> bool {
        match self {
            Self::Dpi(action) => action.valid(),
            Self::SetLight(v) => v.changed_seq > 0,
        }
    }
    pub fn check(&self, state: &Evidence) -> Result<(), CommandError> {
        if !state.available.contains(&self.operation()) {
            return Err(CommandError::Unavailable);
        }
        match self {
            Self::Dpi(action) if !action.matches(state.dpi.changed_seq) => {
                Err(CommandError::Conflict)
            }
            Self::SetLight(toggle) if toggle.changed_seq != state.lighting.changed_seq => {
                Err(CommandError::Conflict)
            }
            _ => Ok(()),
        }
    }
}
#[derive(Debug, Serialize)]
#[serde(tag = "kind", content = "data", rename_all = "camelCase")]
pub enum Response {
    Dpi(dpi::Settings),
    Light(crate::features::lighting::Confirmation),
}
impl Response {
    fn stamp(&mut self, state: &Evidence) {
        match self {
            Self::Dpi(settings) => settings.base.changed_seq = state.dpi.changed_seq,
            Self::Light(result) => result.changed_seq = state.lighting.changed_seq,
        }
    }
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

pub type Sender = oneshot::Sender<Reply>;
pub struct Request {
    pub submitted: AuthorizationOrder,
    pub command: DeviceCommand,
    pub reply: Sender,
    pub deadline: Instant,
    pub started: Arc<AtomicBool>,
}
impl Request {
    pub fn new(command: DeviceCommand) -> (Self, oneshot::Receiver<Reply>) {
        let submitted = AuthorizationOrder::next();
        let (reply, rx) = oneshot::channel();
        (
            Self {
                submitted,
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
    pub lease: Weak<()>,
    pub deadline: Instant,
    pub started: &'a AtomicBool,
    pub caller: &'a Sender,
}
impl Guard<'_> {
    pub fn write_started(&self) -> bool {
        self.started.load(Ordering::Acquire)
    }
    pub fn check(&self) -> Result<(), CommandError> {
        // Closing the UI does not interrupt an edit between two axis writes.
        if self.lease.strong_count() == 0 || (self.caller.is_closed() && !self.write_started()) {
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

impl Outcome {
    pub fn reconcile(mut self, latest: &mut Evidence, wrote: bool) -> Self {
        if let Some(update) = self.observation.as_mut() {
            let Some(time) = update.readback_time(latest, self.sequence, self.sampled_at) else {
                return if wrote {
                    CommandError::Unconfirmed
                } else {
                    CommandError::Conflict
                }
                .into();
            };
            self.sampled_at = time;
            update.accept(latest, time);
            if let Ok(response) = &mut self.reply {
                response.stamp(latest);
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ipc_contract() {
        let command: DeviceCommand = serde_json::from_str(
            r#"{"kind":"dpi","action":{"kind":"select","base":{"changedSeq":1,"configToken":"abc"},"index":2}}"#,
        )
        .unwrap();
        assert!(matches!(
            command,
            DeviceCommand::Dpi(dpi::Action::Select { index: 2, .. })
        ));
        assert!(serde_json::from_str::<DeviceCommand>(
            r#"{"kind":"dpi","action":{"kind":"set","base":{"changedSeq":1,"configToken":"abc"},"value":800,"address":9}}"#
        )
        .is_err());
        assert_eq!(
            serde_json::to_value(CommandError::Unconfirmed).unwrap(),
            "unconfirmed"
        );
    }
    #[test]
    fn readback_and_snapshot_share_the_edit_base() {
        use crate::core::state::Patch;
        let mut evidence = Evidence::default();
        DeviceUpdate::default().accept(&mut evidence, 10);
        let result = Outcome {
            sequence: 1,
            sampled_at: 11,
            observation: Some(DeviceUpdate {
                dpi: Patch::Set(800.into()),
                ..Default::default()
            }),
            reply: Ok(Response::Dpi(dpi::Settings {
                base: dpi::EditBase {
                    changed_seq: 0,
                    config_token: "opaque".into(),
                },
                active: 0,
                stages: vec![800],
                split: false,
                max: 1600,
            })),
        }
        .reconcile(&mut evidence, false);
        let payload = serde_json::to_value(result.reply.unwrap()).unwrap();
        assert_eq!(
            payload["data"]["base"],
            serde_json::json!({"changedSeq":2,"configToken":"opaque"})
        );
        assert_eq!(result.observation.unwrap().edits.dpi, Some(2));
    }
    #[test]
    fn deadline_and_disconnect_stop_new_writes_even_after_an_edit_started() {
        let lease = Arc::new(());
        let (request, rx) = Request::new(DeviceCommand::Dpi(dpi::Action::Inspect));
        let mut guard = Guard {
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
