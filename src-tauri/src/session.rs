//! One reader per response channel. Replacements wait off the coordinator thread.
use crate::{
    adapters::Mode,
    core::{
        identity::Binding,
        state::{Connection, DeviceUpdate},
    },
    monitor::Event,
};
use hidapi::{DeviceInfo, HidApi, HidDevice};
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
    pub worker: JoinHandle<()>,
}

impl Session {
    pub fn start(
        api: Arc<HidApi>,
        info: DeviceInfo,
        mode: Mode,
        binding: Binding,
        tx: SyncSender<Event>,
        previous: Option<JoinHandle<()>>,
    ) -> Self {
        let started = std::time::Instant::now();
        let path = info.path().to_owned();
        let (wake, rx) = mpsc::sync_channel(1);
        let worker = thread::spawn(move || {
            if let Some(previous) = previous {
                let _ = previous.join();
            }
            if matches!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected)) {
                return;
            }
            run(api, info, mode, binding, rx, tx)
        });
        Self {
            started,
            path,
            binding,
            wake,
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
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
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
