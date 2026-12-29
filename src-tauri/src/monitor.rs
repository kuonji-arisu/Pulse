pub use crate::event::Event;
use crate::{
    adapters::identify,
    command::{self, CommandError},
    core::{
        identity::{Binding, DeviceId, EndpointId, Route},
        Commit, Device, Registry,
    },
    hotplug::Watch,
    session::Session,
};
use hidapi::HidApi;
use std::{
    collections::HashMap,
    sync::{
        mpsc::{Receiver, RecvTimeoutError, SyncSender},
        Arc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
#[derive(Default)]
struct Monitor {
    registry: Registry,
    warnings: Warnings,
    sessions: HashMap<EndpointId, Session>,
    retiring: HashMap<EndpointId, JoinHandle<()>>,
}
// Coalesce unresolved edits into one process-local notice. A reused HID path
// never identifies the mouse that was being edited.
#[derive(Default)]
struct Warnings {
    revision: u64,
    pending: Option<u64>,
}
impl Warnings {
    fn raise(&mut self) {
        self.revision += 1;
        self.pending = Some(self.revision);
    }
    fn acknowledge(&mut self, id: u64) {
        if self.pending == Some(id) {
            self.pending = None;
        }
    }
}
impl Monitor {
    fn complete(
        &mut self,
        binding: Binding,
        live: bool,
        mut outcome: command::Outcome,
        wrote: bool,
    ) -> (Option<Commit>, command::Reply) {
        if !live || !self.registry.accepts_result(binding) {
            outcome = CommandError::Unavailable.into();
        }
        if wrote && outcome.reply.is_err() {
            outcome.reply = Err(CommandError::Unconfirmed);
            self.warnings.raise();
        }
        let commit = outcome
            .observation
            .and_then(|u| self.registry.commit(binding, u, outcome.sampled_at));
        (commit, outcome.reply)
    }
    fn dispatch(&self, id: &DeviceId, generation: u64, request: command::Request) {
        let session = self
            .registry
            .command_target(id, generation, request.command.operation())
            .and_then(|binding| {
                self.sessions
                    .get(&binding.route.endpoint)
                    .filter(|s| s.binding == binding)
            });
        let Some(session) = session else {
            let _ = request.reply.send(Err(CommandError::Unavailable));
            return;
        };
        if !request.command.valid() {
            let _ = request.reply.send(Err(CommandError::Invalid));
            return;
        }
        session.dispatch(request);
    }
    fn revoke(&mut self, binding: Binding) {
        if let Some(session) = self
            .sessions
            .get_mut(&binding.route.endpoint)
            .filter(|s| s.binding == binding)
        {
            session.revoke_commands();
        }
    }
    fn retire(&mut self, endpoint: EndpointId) {
        let session = self.sessions.remove(&endpoint).unwrap();
        self.registry.remove(session.binding);
        drop(session.wake);
        self.retiring.insert(endpoint, session.worker);
    }
    fn scan(&mut self, tx: &SyncSender<Event>, manual: bool) -> Result<bool, hidapi::HidError> {
        let api = Arc::new(HidApi::new()?);
        let targets: Vec<_> = api
            .device_list()
            .filter_map(|info| {
                let adapter = identify(info)?;
                Some((EndpointId::from_path(info.path().to_bytes()), adapter, info))
            })
            .collect();
        self.retiring.retain(|_, worker| !worker.is_finished());
        let mut changed = false;
        let removed: Vec<_> = self
            .sessions
            .keys()
            .filter(|id| !targets.iter().any(|(endpoint, _, _)| endpoint == *id))
            .copied()
            .collect();
        for endpoint in removed {
            self.retire(endpoint);
            changed = true;
        }
        for (endpoint, adapter, info) in targets {
            if let Some(session) = self.sessions.get(&endpoint) {
                if manual
                    && adapter.acquisition.policy.on_refresh
                    && adapter.acquisition.query.is_some()
                {
                    let _ = session.wake.try_send(());
                }
                continue;
            }
            let route = Route {
                endpoint,
                address: None,
            };
            let binding = self.registry.bind(route, adapter.profile(), None);
            let session = Session::start(
                api.clone(),
                info.clone(),
                adapter,
                binding,
                tx.clone(),
                self.retiring.remove(&endpoint),
            );
            self.sessions.insert(endpoint, session);
            changed = true;
        }
        Ok(changed)
    }
}

#[derive(Default, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Discovery {
    #[default]
    Starting,
    Ready,
    Failed,
}

pub fn run(
    tx: SyncSender<Event>,
    rx: Receiver<Event>,
    mut publish: impl FnMut(Vec<Device>, Option<Commit>, Discovery, Option<u64>) -> Option<Instant>,
) {
    let watch = Watch::start(tx.clone());
    let fallback = Duration::from_secs(if watch.is_some() { 120 } else { 10 });
    let mut monitor = Monitor::default();
    let mut deadline = Instant::now();
    let mut discovery = Discovery::Starting;
    let mut next_publish: Option<Instant> = None;
    loop {
        let now = Instant::now();
        if next_publish.is_some_and(|at| at <= now) {
            next_publish = publish(
                monitor.registry.snapshot(),
                None,
                discovery,
                monitor.warnings.pending,
            );
        }
        let remaining = next_publish
            .map_or(deadline, |at| deadline.min(at))
            .saturating_duration_since(Instant::now());
        let event = if remaining.is_zero() {
            Err(RecvTimeoutError::Timeout)
        } else {
            rx.recv_timeout(remaining)
        };
        let commit = match event {
            Ok(Event::Command(id, generation, request)) => {
                monitor.dispatch(&id, generation, request);
                continue;
            }
            Ok(Event::Acknowledge(id)) => {
                monitor.warnings.acknowledge(id);
                None
            }
            Ok(Event::Completed(binding, lease, outcome, reply, wrote)) => {
                let (commit, result) =
                    monitor.complete(binding, lease.upgrade().is_some(), outcome, wrote);
                let warn = matches!(result, Err(CommandError::Unconfirmed));
                let _ = reply.send(result);
                if commit.is_none() && !warn {
                    continue;
                }
                commit
            }
            Ok(Event::Removed(path, at)) => {
                deadline = deadline.min(Instant::now() + Duration::from_millis(350));
                let Some(endpoint) = monitor.sessions.iter().find_map(|(id, s)| {
                    (s.started <= at && s.path.to_bytes().eq_ignore_ascii_case(path.as_bytes()))
                        .then_some(*id)
                }) else {
                    continue;
                };
                monitor.retire(endpoint);
                None
            }
            Ok(Event::PreferencesChanged) => None,
            Ok(Event::Topology) => {
                deadline = deadline.min(Instant::now() + Duration::from_millis(350));
                continue;
            }

            Ok(Event::Sample(binding, update, time)) => {
                if update.available == Some(&[]) {
                    monitor.revoke(binding)
                }
                let Some(commit) = monitor.registry.commit(binding, update, time) else {
                    continue;
                };
                Some(commit)
            }
            Ok(Event::Status(binding, status)) => {
                monitor.revoke(binding);
                if !monitor.registry.status(binding, status) {
                    continue;
                }
                None
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) if Instant::now() < deadline => continue,
            Ok(Event::Refresh(_)) | Err(RecvTimeoutError::Timeout) => {
                let result = monitor.scan(&tx, event.is_ok());
                let (next, changed, delay) = match result {
                    Ok(changed) => (Discovery::Ready, changed, fallback),
                    Err(error) => {
                        if discovery != Discovery::Failed {
                            eprintln!("HID discovery failed: {error}");
                        }
                        (Discovery::Failed, false, Duration::from_secs(5))
                    }
                };
                deadline = Instant::now() + delay;
                if changed || next != discovery {
                    discovery = next;
                    next_publish = publish(
                        monitor.registry.snapshot(),
                        None,
                        discovery,
                        monitor.warnings.pending,
                    );
                }
                if let Ok(Event::Refresh(reply)) = event {
                    // The caller may already have closed its panel.
                    let _ = reply.send(discovery == Discovery::Ready);
                }
                continue;
            }
        };
        next_publish = publish(
            monitor.registry.snapshot(),
            commit,
            discovery,
            monitor.warnings.pending,
        );
    }
}

#[test]
fn retired_write_retains_warning_without_touching_replacement() {
    use crate::adapters::vt3s_pro_v2::WIRELESS;
    let mut m = Monitor::default();
    let route = Route {
        endpoint: EndpointId::from_path(b"receiver"),
        address: None,
    };
    let old = m.registry.bind(route, WIRELESS.profile(), None);
    let new = m.registry.bind(route, WIRELESS.profile(), None);
    let (_, reply) = m.complete(old, false, CommandError::Unavailable.into(), false);
    assert_eq!(reply.unwrap_err(), CommandError::Unavailable);
    assert_eq!(m.warnings.pending, None);
    use crate::core::state::DeviceUpdate;
    let outcome = command::Outcome {
        observation: Some(DeviceUpdate {
            dpi: crate::core::state::Patch::Set(crate::features::dpi::Value::Scalar(810)),
            ..Default::default()
        }),
        ..CommandError::Unconfirmed.into()
    };
    let (commit, reply) = m.complete(old, false, outcome, true);
    assert!(commit.is_none());
    assert_eq!(reply.unwrap_err(), CommandError::Unconfirmed);
    let warning = m.warnings.pending.unwrap();
    let d = &m.registry.snapshot()[0];
    assert_eq!(d.generation, new.generation);
    assert!(d.samples.dpi.is_none());
    m.warnings.raise();
    m.warnings.acknowledge(warning);
    assert!(m.warnings.pending.is_some());
    m.warnings.acknowledge(m.warnings.pending.unwrap());
    assert_eq!(m.warnings.pending, None);
}
