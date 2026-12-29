use crate::{
    command::{CommandError, DeviceCommand, Reply, Request},
    core::identity::DeviceId,
    monitor::Event,
    State,
};
use std::sync::atomic::Ordering;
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
