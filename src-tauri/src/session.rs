//! One reader per response channel. Replacements wait off the coordinator thread.
use crate::{
    acquisition::Acquisition,
    adapters::Adapter,
    command::{CommandError, Guard, Request},
    core::{
        identity::Binding,
        state::{Connection, DeviceUpdate},
    },
    event::Event,
    features::Observations,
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

pub struct Session {
    pub binding: Binding,
    pub started: std::time::Instant,
    pub path: std::ffi::CString,
    pub wake: SyncSender<()>,
    commands: SyncSender<(Request, std::sync::Weak<()>)>,
    lease: Arc<()>,
    pub worker: JoinHandle<()>,
}

impl Session {
    pub fn dispatch(&self, request: Request) {
        use std::sync::mpsc::TrySendError;
        match self
            .commands
            .try_send((request, Arc::downgrade(&self.lease)))
        {
            Ok(()) => {}
            Err(TrySendError::Full((r, _))) => {
                let _ = r.reply.send(Err(CommandError::Busy));
            }
            Err(TrySendError::Disconnected((r, _))) => {
                let _ = r.reply.send(Err(CommandError::Unavailable));
            }
        }
    }

    // Existing weak references stay invalid after this link becomes writable again.
    pub fn revoke_commands(&mut self) {
        if Arc::weak_count(&self.lease) > 0 {
            self.lease = Arc::new(());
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
        let (wake, rx) = mpsc::sync_channel(1);
        let (commands, requests) = mpsc::sync_channel::<(Request, std::sync::Weak<()>)>(1);
        let worker = thread::spawn(move || {
            if let Some(previous) = previous {
                let _ = previous.join();
            }
            let mut plan = adapter.acquisition;
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Disconnected) => return,
                Ok(()) => plan.policy.on_connect |= plan.policy.on_refresh,
                Err(mpsc::TryRecvError::Empty) => {}
            }
            // The response collections are independent of the blocking telemetry reader.
            let telemetry = &Observations::default();
            thread::scope(|scope| {
                if let Some(execute) = adapter.execute {
                    let (api, info, tx) = (api.clone(), info.clone(), tx.clone());
                    scope.spawn(move || {
                        serve(
                            requests,
                            binding,
                            &tx,
                            telemetry,
                            |command, guard, observations| {
                                execute(&api, &info, command, guard, observations)
                            },
                        )
                    });
                }
                run(api, info, plan, binding, rx, tx, telemetry)
            })
        });
        Self {
            started,
            path,
            binding,
            wake,
            commands,
            lease: Arc::new(()),
            worker,
        }
    }
}

fn serve(
    requests: Receiver<(Request, std::sync::Weak<()>)>,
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
    plan: Acquisition,
    binding: Binding,
    rx: Receiver<()>,
    tx: SyncSender<Event>,
    telemetry: &Observations,
) {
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
            match wait {
                Some(d) => match rx.recv_timeout(d) {
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => query = true,
                    Ok(()) => query = policy.on_refresh,
                },
                None => {
                    if rx.recv().is_err() {
                        return;
                    }
                    query = policy.on_refresh;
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
                let mut b = [0; 256];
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
                    Ok(()) => query = policy.on_refresh,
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
            state.available = &[];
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
            Ok(()) => query = policy.on_refresh,
            Err(RecvTimeoutError::Timeout) => query = policy.on_connect,
        }
    }
}

#[cfg(test)]
mod tests;
