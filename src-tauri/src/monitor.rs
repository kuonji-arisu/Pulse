use crate::{
    adapters::{identify, Mode},
    command::{self, CommandError},
    core::{
        identity::{Binding, DeviceId, EndpointId, Route},
        state::{Connection, DeviceUpdate},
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
pub enum Event {
    Command(DeviceId, u64, command::Request),
    Completed(
        Binding,
        std::sync::Weak<()>,
        command::Outcome,
        command::Sender,
    ),
    Topology,
    PreferencesChanged,
    Removed(String, Instant),
    Refresh(tokio::sync::oneshot::Sender<bool>),
    Sample(Binding, DeviceUpdate, u64),
    Status(Binding, Connection),
}

#[derive(Default)]
struct Monitor {
    registry: Registry,
    sessions: HashMap<EndpointId, Session>,
    retiring: HashMap<EndpointId, JoinHandle<()>>,
}
impl Monitor {
    fn dispatch(&self, id: &DeviceId, generation: u64, request: command::Request) {
        let session = self
            .registry
            .command_target(id, generation, &request.command)
            .and_then(|binding| {
                self.sessions
                    .get(&binding.route.endpoint)
                    .filter(|s| s.binding == binding)
            });
        let Some(session) = session else {
            let _ = request.reply.send(Err(CommandError::Unavailable));
            return;
        };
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
                if manual && matches!(adapter.mode, Mode::Poll { .. }) {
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
    mut publish: impl FnMut(Vec<Device>, Option<Commit>, Discovery) -> Option<Instant>,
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
            next_publish = publish(monitor.registry.snapshot(), None, discovery);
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
            Ok(Event::Completed(binding, lease, outcome, reply)) => {
                if lease.upgrade().is_none() || !monitor.registry.accepts_result(binding) {
                    let _ = reply.send(Err(CommandError::Unavailable));
                    continue;
                }
                let commit = outcome.observation.and_then(|u| {
                    monitor
                        .registry
                        .commit(binding, u, crate::session::timestamp())
                });
                let _ = reply.send(outcome.reply);
                if commit.is_none() {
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
                if update.commands_available == Some(false) {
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
                    next_publish = publish(monitor.registry.snapshot(), None, discovery);
                }
                if let Ok(Event::Refresh(reply)) = event {
                    // The caller may already have closed its panel.
                    let _ = reply.send(discovery == Discovery::Ready);
                }
                continue;
            }
        };
        next_publish = publish(monitor.registry.snapshot(), commit, discovery);
    }
}
