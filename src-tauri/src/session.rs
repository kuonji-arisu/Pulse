//! One reader per response channel. Replacements wait off the coordinator thread.
mod reports;
use crate::{
    adapters::{Adapter, Mode},
    command::{CommandError, Guard, Request},
    core::{
        identity::Binding,
        state::{Connection, DeviceUpdate},
    },
    monitor::Event,
};
use hidapi::{DeviceInfo, HidApi, HidDevice};
pub use reports::Reports;
use std::{
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, SystemTime, UNIX_EPOCH},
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
            if matches!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected)) {
                return;
            }
            // The response collections are independent of the blocking telemetry reader.
            thread::scope(|scope| {
                if let Some(execute) = adapter.execute {
                    let (api, info, tx) = (api.clone(), info.clone(), tx.clone());
                    scope.spawn(move || {
                        for (request, lease) in requests {
                            let guard = Guard {
                                lease: lease.clone(),
                                deadline: request.deadline,
                                started: &request.started,
                                caller: &request.reply,
                            };
                            let result = match guard.check() {
                                Ok(()) => execute(&api, &info, request.command, &guard),
                                Err(error) => error.into(),
                            };
                            if tx
                                .send(Event::Completed(binding, lease, result, request.reply))
                                .is_err()
                            {
                                break;
                            }
                        }
                    });
                }
                run(api, info, adapter.mode, binding, rx, tx)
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

pub fn query(
    dev: &HidDevice,
    request: &[u8],
    parse: fn(&[u8]) -> Option<DeviceUpdate>,
) -> Option<DeviceUpdate> {
    exchange(
        request,
        parse,
        |packet| dev.write(packet).ok(),
        |buf| dev.read_timeout(buf, 700).ok(),
    )
}
fn exchange(
    request: &[u8],
    parse: fn(&[u8]) -> Option<DeviceUpdate>,
    write: impl FnOnce(&[u8]) -> Option<usize>,
    mut read: impl FnMut(&mut [u8]) -> Option<usize>,
) -> Option<DeviceUpdate> {
    if write(request)? != request.len() {
        return None;
    }
    let mut b = [0; 65];
    for _ in 0..4 {
        let n = read(&mut b)?;
        if n == 0 {
            break;
        }
        if let Some(update) = parse(&b[..n]) {
            return Some(update);
        }
    }
    None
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

pub fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn run(
    api: Arc<HidApi>,
    info: DeviceInfo,
    mode: Mode,
    binding: Binding,
    rx: Receiver<()>,
    tx: SyncSender<Event>,
) {
    let mut backoff = PollBackoff::default();
    let send = |update| {
        let time = timestamp();
        tx.send(Event::Sample(binding, update, time)).is_ok()
    };
    loop {
        let (delay, failure) = match info.open_device(&api) {
            Err(_) => (5, Some(Connection::Busy)),
            Ok(dev) => match mode {
                Mode::Stream(parse) => {
                    let mut b = [0; 256];
                    while let Ok(n) = dev.read_timeout(&mut b, 5000) {
                        if matches!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected)) {
                            return;
                        }
                        if let Some(update) = parse(&b[..n]) {
                            if !send(update) {
                                return;
                            }
                        }
                    }
                    (3, Some(Connection::Reconnecting))
                }
                Mode::Poll {
                    seconds,
                    request,
                    parse,
                } => {
                    if let Some(u) = query(&dev, &request(), parse) {
                        if !send(u) {
                            return;
                        }
                        (backoff.delay(seconds, true), None)
                    } else {
                        (backoff.delay(seconds, false), Some(Connection::Timeout))
                    }
                }
            },
        };
        if let Some(status) = failure {
            if tx.send(Event::Status(binding, status)).is_err() {
                return;
            }
        }
        if matches!(
            rx.recv_timeout(Duration::from_secs(delay)),
            Err(RecvTimeoutError::Disconnected)
        ) {
            return;
        }
    }
}

#[test]
fn t12_single_query_ignores_unrelated_reply() {
    let Mode::Poll { request, parse, .. } = crate::adapters::g87_v2::profile(0x3033).unwrap().mode
    else {
        panic!()
    };
    let (mut writes, mut reads) = (0, 0);
    let update = exchange(
        &request(),
        parse,
        |packet| {
            writes += 1;
            Some(packet.len())
        },
        |buf| {
            reads += 1;
            if reads == 2 {
                buf[..5].copy_from_slice(&[170, 5, 0, 28, 56]);
                buf[40] = 228;
            }
            Some(64)
        },
    )
    .unwrap();
    assert_eq!((writes, reads), (1, 2));
    assert_eq!(update.level, crate::core::state::Patch::Set(100));
}

#[test]
fn poll_backoff_is_bounded_and_resets_on_success() {
    let mut retry = PollBackoff::default();
    assert_eq!(
        [(); 6].map(|_| retry.delay(180, false)),
        [10, 30, 60, 120, 180, 180]
    );
    assert_eq!(retry.delay(180, true), 180);
    assert_eq!([(); 4].map(|_| retry.delay(30, false)), [10, 30, 30, 30]);
}
