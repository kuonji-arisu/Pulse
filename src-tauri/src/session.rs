//! One reader per response channel. Replacements wait off the coordinator thread.
use crate::{
    adapters::{Adapter, CommandChannel},
    command::{CommandError, Guard, Request},
    core::{
        identity::Binding,
        state::{Connection, DeviceUpdate},
    },
    event::Event,
    features::{Grants, Observations},
};
use hidapi::{DeviceInfo, HidApi};
use std::{
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
        Arc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

type Job = (Request, std::sync::Weak<()>);
pub struct Session {
    pub binding: Binding,
    pub started: std::time::Instant,
    pub path: std::ffi::CString,
    wake: SyncSender<Option<Job>>,
    commands: SyncSender<Option<Job>>,
    grants: Arc<Grants>,
    pub worker: JoinHandle<()>,
}

impl Session {
    pub fn refresh(&self) {
        let _ = self.wake.try_send(None);
    }
    pub fn dispatch(&self, request: Request) {
        use std::sync::mpsc::TrySendError;
        let lease = self
            .grants
            .lease(request.command.operation(), request.submitted);
        if lease.strong_count() == 0 {
            let _ = request.reply.send(Err(CommandError::Unavailable));
            return;
        }
        let job = (request, lease);
        match self.commands.try_send(Some(job)) {
            Ok(()) | Err(TrySendError::Full(None) | TrySendError::Disconnected(None)) => {}
            Err(TrySendError::Full(Some((r, _)))) => {
                let _ = r.reply.send(Err(CommandError::Busy));
            }
            Err(TrySendError::Disconnected(Some((r, _)))) => {
                let _ = r.reply.send(Err(CommandError::Unavailable));
            }
        }
    }

    #[cfg(test)]
    pub fn join(self) {
        drop(self.wake);
        drop(self.commands);
        self.worker.join().unwrap();
    }

    pub fn start(
        api: Arc<HidApi>,
        info: DeviceInfo,
        adapter: Adapter,
        binding: Binding,
        tx: SyncSender<Event>,
        previous: Option<JoinHandle<()>>,
    ) -> Self {
        let started = std::time::Instant::now();
        let path = info.path().to_owned();
        let (wake, rx) = mpsc::sync_channel::<Option<Job>>(1);
        let independent = matches!(adapter.execute, Some(CommandChannel::Independent(_)));
        let (commands, requests) = mpsc::sync_channel::<Option<Job>>(1);
        let grants = Arc::new(Grants::default());
        let observations = Observations::new(&grants);
        let worker = thread::spawn(move || {
            if let Some(previous) = previous {
                let _ = previous.join();
            }
            let mut plan = adapter.acquisition;
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Disconnected) => return,
                Ok(None) => plan.policy.on_connect |= plan.policy.on_refresh,
                Ok(Some((r, _))) => {
                    let _ = r.reply.send(Err(CommandError::Unavailable));
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
            // The response collections are independent of the blocking telemetry reader.
            let telemetry = &observations;
            thread::scope(|scope| {
                if let Some(CommandChannel::Independent(execute)) = adapter.execute {
                    let (api, info, tx) = (api.clone(), info.clone(), tx.clone());
                    scope.spawn(move || {
                        serve(
                            requests.into_iter().flatten(),
                            binding,
                            &tx,
                            telemetry,
                            |command, guard, observations| {
                                execute(&api, &info, command, guard, observations)
                            },
                        )
                    });
                }
                run(
                    api,
                    info,
                    Adapter {
                        acquisition: plan,
                        ..adapter
                    },
                    binding,
                    rx,
                    tx,
                    telemetry,
                )
            })
        });
        Self {
            started,
            path,
            binding,
            commands: if independent { commands } else { wake.clone() },
            wake,
            grants,
            worker,
        }
    }
}

fn serve(
    requests: impl IntoIterator<Item = Job>,
    binding: Binding,
    tx: &SyncSender<Event>,
    telemetry: &Observations,
    mut execute: impl FnMut(
        crate::command::DeviceCommand,
        &Guard<'_>,
        &Observations,
    ) -> crate::command::Outcome,
) {
    for (request, lease) in requests {
        let guard = Guard {
            lease: lease.clone(),
            deadline: request.deadline,
            started: &request.started,
            caller: &request.reply,
        };
        let result = match guard
            .check()
            .and_then(|_| request.command.check(&telemetry.lock()))
        {
            Ok(()) => execute(request.command, &guard, telemetry),
            Err(error) => error.into(),
        };
        let wrote = request.started.load(std::sync::atomic::Ordering::Acquire);
        // Serialize observation checks and enqueueing with the stream reader.
        let mut latest = telemetry.lock();
        let result = result.reconcile(&mut latest, wrote);
        if tx
            .send(Event::Completed(
                binding,
                lease,
                result,
                request.reply,
                wrote,
            ))
            .is_err()
        {
            break;
        }
    }
}
#[derive(Default)]
struct PollBackoff(usize);
impl PollBackoff {
    fn delay(&mut self, seconds: u64, success: bool) -> u64 {
        if success {
            self.0 = 0;
            return seconds;
        }
        let delay = [10, 30, 60, 120, 180][self.0];
        self.0 = (self.0 + 1).min(4);
        delay.min(seconds)
    }
}

fn run(
    api: Arc<HidApi>,
    info: DeviceInfo,
    adapter: Adapter,
    binding: Binding,
    rx: Receiver<Option<Job>>,
    tx: SyncSender<Event>,
    telemetry: &Observations,
) {
    let plan = adapter.acquisition;
    let mut backoff = PollBackoff::default();
    let send = |mut update: DeviceUpdate| {
        let mut latest = telemetry.lock();
        let time = crate::core::observation::timestamp();
        update.accept(&mut latest, time);
        tx.send(Event::Sample(binding, update, time)).is_ok()
    };
    let policy = plan.policy;
    let mut query = policy.on_connect;
    let mut due = policy
        .interval
        .map(|s| std::time::Instant::now() + Duration::from_secs(s));
    loop {
        if plan.stream.is_none() && !query {
            let wait = due.map(|at| at.saturating_duration_since(std::time::Instant::now()));
            let work = match wait {
                Some(d) => rx.recv_timeout(d),
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match work {
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => query = true,
                Ok(None) => query = policy.on_refresh,
                Ok(Some(job)) => {
                    serve([job], binding, &tx, telemetry, |cmd, g, t| {
                        match adapter.execute {
                            Some(CommandChannel::Shared(execute)) => {
                                execute(&api, &info, cmd, g, t)
                            }
                            _ => CommandError::Unavailable.into(),
                        }
                    });
                    continue;
                }
            }
            if !query {
                continue;
            }
        }
        let failure = match info.open_device(&api) {
            Err(_) => Connection::Busy,
            Ok(dev) => loop {
                if query {
                    query = false;
                    let reply = plan.exchange(
                        |b| dev.write(b).ok(),
                        |b, t| dev.read_timeout(b, t).ok(),
                        send,
                    );
                    due = policy.interval.map(|s| {
                        std::time::Instant::now()
                            + Duration::from_secs(backoff.delay(s, reply.is_some()))
                    });
                    if let Some(u) = reply {
                        if !send(u) {
                            return;
                        }
                    } else if plan.stream.is_none() {
                        break Connection::Timeout;
                    }
                }
                let Some(parse) = plan.stream else {
                    break Connection::Reporting;
                };
                let mut b = [0; crate::acquisition::STREAM_BUFFER_SIZE];
                let limit = if policy.on_refresh { 200 } else { 5000 };
                let wait = due.map_or(limit, |at| {
                    at.saturating_duration_since(std::time::Instant::now())
                        .as_millis()
                        .clamp(1, limit)
                });
                let Ok(n) = dev.read_timeout(&mut b, wait as i32) else {
                    break Connection::Reconnecting;
                };
                match rx.try_recv() {
                    Err(mpsc::TryRecvError::Disconnected) => return,
                    Ok(None) => query = policy.on_refresh,
                    _ => {}
                }
                if n > 0 && parse(&b[..n]).is_some_and(|u| !send(u)) {
                    return;
                }
                query |= due.is_some_and(|at| std::time::Instant::now() >= at);
            },
        };
        if failure == Connection::Reporting {
            continue;
        }
        {
            let mut state = telemetry.lock();
            state.set_available(&[]);
            if tx.send(Event::Status(binding, failure)).is_err() {
                return;
            }
        }
        if failure == Connection::Timeout {
            continue;
        }
        let delay = if failure == Connection::Busy { 5 } else { 3 };
        match rx.recv_timeout(Duration::from_secs(delay)) {
            Err(RecvTimeoutError::Disconnected) => return,
            Ok(None) => query = policy.on_refresh,
            Ok(Some((request, _))) => {
                let _ = request.reply.send(Err(CommandError::Unavailable));
            }
            Err(RecvTimeoutError::Timeout) => query = policy.on_connect,
        }
    }
}

#[cfg(test)]
mod tests;
