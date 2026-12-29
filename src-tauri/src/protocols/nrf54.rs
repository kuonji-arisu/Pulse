//! VT_nrf54L receiver, Windows HID collections. See docs/vt3s-pro-v2.md.
use crate::{
    command::{CommandError as Error, Guard},
    dpi::{Action, Reading, Settings, Telemetry},
    session::Reports,
};

use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;

type Result<T> = std::result::Result<T, Error>;
const OUTPUT: u8 = 6;
const FEATURE: u8 = 8;
const RECEIVER: u8 = 0xa5;
const READ: u8 = 0xa4;
const WRITE: u8 = 0xa5;
const CONFIG_BASE: u16 = 0x600;
const STRIDE: u16 = 0x400;
const PROFILES: u8 = 8;
const SLOTS: u8 = 7;
const MAX_DPI: u16 = 60000;
const PROFILE: u16 = 0x10c;
const X: u16 = 648;
const Y: u16 = 712;
const ENABLED: u16 = 662;
const CURRENT: u16 = 664;

fn exchange(reports: &Reports, packet: &[u8], guard: &Guard) -> Result<[u8; 33]> {
    reports.send(packet, 33)?;
    for _ in 0..5 {
        guard.check()?;
        std::thread::sleep(Duration::from_millis(15));
        guard.check()?;
        // On this receiver, the ACK replaces the feature ID.
        let b = reports.feature::<33>(FEATURE)?;
        match b[0] {
            1 => return Ok(b),
            2 => std::thread::sleep(Duration::from_millis(100)),
            _ => return Err(Error::Io),
        }
    }
    Err(Error::Busy)
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Config {
    base: u16,
    active: u8,
    stages: Vec<[u16; 2]>,
}

struct Channel<F>(F);
impl<F: FnMut(&[u8]) -> Result<[u8; 33]>> Channel<F> {
    fn read(&mut self, address: u16, size: u8) -> Result<[u8; 33]> {
        let [lo, hi] = address.to_le_bytes();
        (self.0)(&[OUTPUT, RECEIVER, READ, size, lo, hi, 0, 0])
    }
    fn write(&mut self, address: u16, data: &[u8]) -> Result<()> {
        let [lo, hi] = address.to_le_bytes();
        let mut packet = vec![OUTPUT, RECEIVER, WRITE, data.len() as u8, lo, hi, 0, 0];
        packet.extend(data);
        (self.0)(&packet).map(|_| ())
    }
    fn config(&mut self) -> Result<Config> {
        let p = self.read(PROFILE, 1)?[4];
        if p >= PROFILES {
            return Err(Error::Invalid);
        }
        let base = CONFIG_BASE + STRIDE * u16::from(p);
        let last = self.read(base + ENABLED, 1)?[4];
        if last >= SLOTS {
            return Err(Error::Invalid);
        }
        let x = self.read(base + X, 2 * SLOTS)?;
        let y = self.read(base + Y, 2 * SLOTS)?;
        let active = self.read(base + CURRENT, 1)?[4];
        if active > last || self.read(PROFILE, 1)?[4] != p {
            return Err(Error::Conflict);
        }
        let mut stages = Vec::new();
        for i in 0..=last {
            let k = 4 + usize::from(i) * 2;
            let pair = [x, y].map(|a| u16::from_le_bytes([a[k], a[k + 1]]));
            if !pair.iter().all(|v| (1..=MAX_DPI).contains(v)) {
                return Err(Error::Invalid);
            }
            stages.push(pair);
        }
        Ok(Config {
            base,
            active,
            stages,
        })
    }
}

impl Config {
    fn settings(&self) -> Settings {
        let mut hash = DefaultHasher::new();
        self.hash(&mut hash);
        Settings {
            revision: format!("{:016x}", hash.finish()),
            active: self.active,
            stages: self.stages.iter().map(|v| v[0]).collect(),
            split: self.stages[usize::from(self.active)][0]
                != self.stages[usize::from(self.active)][1],
            max: MAX_DPI,
        }
    }

    fn reading(&self) -> Reading {
        Reading {
            profile: ((self.base - CONFIG_BASE) / STRIDE) as u8,
            stage: self.active,
            axes: self.stages[usize::from(self.active)],
        }
    }
    fn observed(&self, stamp: Stamp, error: Option<Error>) -> Readback {
        Readback {
            settings: self.settings(),
            reading: self.reading(),
            sequence: stamp.sequence,
            sampled_at: stamp.sampled_at,
            error,
        }
    }
}
#[derive(Clone, Copy)]
struct Stamp {
    sequence: u64,
    sampled_at: u64,
}
impl Stamp {
    fn begin(telemetry: &Telemetry) -> Self {
        Self {
            sequence: telemetry.sequence(),
            sampled_at: crate::session::timestamp(),
        }
    }
}
#[derive(Debug)]
pub struct Readback {
    pub reading: Reading,
    pub sequence: u64,
    pub sampled_at: u64,
    pub settings: Settings,
    pub error: Option<Error>,
}
pub fn execute(reports: &Reports, action: Action, guard: &Guard) -> Result<Readback> {
    Channel(|packet: &[u8]| exchange(reports, packet, guard)).execute(action, guard)
}
impl<F: FnMut(&[u8]) -> Result<[u8; 33]>> Channel<F> {
    fn execute(&mut self, action: Action, guard: &Guard) -> Result<Readback> {
        let mut guarded = Channel(|packet: &[u8]| {
            if packet[2] == WRITE {
                guard.before_write()?
            } else {
                guard.check()?
            }
            (self.0)(packet)
        });
        guarded.apply(action, guard.telemetry)
    }
    fn check_target(&mut self, config: &Config, stamp: Stamp, telemetry: &Telemetry) -> Result<()> {
        let reading = config.reading();
        if self.read(PROFILE, 1)?[4] != reading.profile
            || self.read(config.base + CURRENT, 1)?[4] != reading.stage
            || telemetry.lock().conflicts(stamp.sequence, reading)
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    fn verify(&mut self, expected: &Config, telemetry: &Telemetry) -> Result<Readback> {
        let stamp = Stamp::begin(telemetry);
        let actual = self.config().map_err(|_| Error::Unconfirmed)?;
        Ok(actual.observed(stamp, (&actual != expected).then_some(Error::Unconfirmed)))
    }

    fn apply(&mut self, action: Action, telemetry: &Telemetry) -> Result<Readback> {
        let stamp = Stamp::begin(telemetry);
        let mut expected = self.config()?;
        let current = expected.settings();
        match action {
            Action::Inspect => return Ok(expected.observed(stamp, None)),
            Action::Set { revision, .. } | Action::Select { revision, .. }
                if revision != current.revision =>
            {
                return Ok(expected.observed(stamp, Some(Error::Conflict)))
            }
            Action::Select { index, .. } => {
                if usize::from(index) >= expected.stages.len() {
                    return Err(Error::Invalid);
                }
                if index == expected.active {
                    return Ok(expected.observed(stamp, None));
                }
                self.check_target(&expected, stamp, telemetry)?;
                expected.active = index;
                // An ACK may be lost after a successful write. Verify without retrying.
                let _ = self.write(expected.base + CURRENT, &[index]);
            }
            Action::Set { value, .. } => {
                if !(1..=MAX_DPI).contains(&value) {
                    return Err(Error::Invalid);
                }
                let index = usize::from(expected.active);
                let old = expected.stages[index];
                if old == [value; 2] {
                    return Ok(expected.observed(stamp, None));
                }
                self.check_target(&expected, stamp, telemetry)?;
                let offset = expected.base + 2 * u16::from(expected.active);
                for (axis, address) in [X, Y].into_iter().enumerate() {
                    if old[axis] == value {
                        continue;
                    }
                    if axis == 1 && old[0] != value {
                        let latest = telemetry.lock();
                        let mut target = expected.reading();
                        target.axes = [value; 2];
                        if latest.conflicts(stamp.sequence, expected.reading())
                            && latest.reading != Some(target)
                        {
                            drop(latest);
                            let mut actual = self.verify(&expected, telemetry)?;
                            actual.error = Some(Error::Unconfirmed);
                            return Ok(actual);
                        }
                    }
                    expected.stages[index][axis] = value;
                    if self.write(offset + address, &value.to_le_bytes()).is_err() {
                        let verified = self.verify(&expected, telemetry)?;
                        // Only an outstanding Y write can invalidate this complete readback.
                        if verified.error.is_some() || axis == 1 || old[1] == value {
                            return Ok(verified);
                        }
                    }
                }
            }
        }
        self.verify(&expected, telemetry)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        adapters::vt3s_pro_v2::observed,
        command::{Outcome, Response},
        core::state::Patch,
    };

    fn mock(
        writes: &mut Vec<Vec<u8>>,
        fail_y: bool,
    ) -> Channel<impl FnMut(&[u8]) -> Result<[u8; 33]> + '_> {
        let mut mem = [0u8; 4096];
        mem[0x10c] = 1;
        mem[0xc96] = 1;
        mem[0xc98] = 1;
        for addr in [0xc88, 0xcc8] {
            mem[addr..addr + 4].copy_from_slice(&[144, 1, 32, 3]);
        }
        Channel(move |packet: &[u8]| {
            assert_eq!(packet[..2], [6, 165]);
            let address = usize::from(u16::from_le_bytes([packet[4], packet[5]]));
            let bytes = &mut mem[address..address + usize::from(packet[3])];
            let mut reply = [0; 33];
            if packet[2] == 164 {
                reply[4..4 + bytes.len()].copy_from_slice(bytes);
            } else {
                assert_eq!(packet[2], 165);
                writes.push(packet.to_vec());
                if fail_y && address == 0xcca {
                    return Err(Error::Io);
                }
                bytes.copy_from_slice(&packet[8..]);
                if address == 0xc8a {
                    return Err(Error::Io);
                } // applied, ACK lost
            }
            Ok(reply)
        })
    }

    use crate::command::{DeviceCommand, Request};
    use std::sync::Arc;
    fn run(
        channel: &mut Channel<impl FnMut(&[u8]) -> Result<[u8; 33]>>,
        action: Action,
    ) -> Outcome {
        let lease = Arc::new(());
        let (request, _rx) = Request::new(DeviceCommand::Dpi(action));
        let guard = Guard {
            telemetry: &Default::default(),
            lease: Arc::downgrade(&lease),
            deadline: request.deadline,
            started: &request.started,
            caller: &request.reply,
        };
        let DeviceCommand::Dpi(action) = request.command;
        channel
            .execute(action, &guard)
            .map(observed)
            .unwrap_or_else(Outcome::from)
    }
    #[test]
    fn edit_current_pair_and_select_existing_stage() {
        let mut writes = vec![];
        let mut channel = mock(&mut writes, false);
        let Response::Dpi(original) = run(&mut channel, Action::Inspect).reply.unwrap();
        assert_eq!(original.stages, [400, 800]);
        let Response::Dpi(changed) = run(
            &mut channel,
            Action::Set {
                revision: original.revision,
                value: 1600,
            },
        )
        .reply
        .unwrap();
        assert_eq!(changed.stages, [400, 1600]);
        assert!(!changed.split);
        let Response::Dpi(selected) = run(
            &mut channel,
            Action::Select {
                revision: changed.revision,
                index: 0,
            },
        )
        .reply
        .unwrap();
        assert_eq!(selected.active, 0);
        drop(channel);
        assert_eq!(
            writes,
            [
                vec![6, 165, 165, 2, 0x8a, 12, 0, 0, 64, 6],
                vec![6, 165, 165, 2, 0xca, 12, 0, 0, 64, 6],
                vec![6, 165, 165, 1, 0x98, 12, 0, 0, 0]
            ]
        );
    }
    #[test]
    fn stale_invalid_and_unchanged_commands_never_write() {
        let mut writes = vec![];
        let mut channel = mock(&mut writes, false);
        let revision = channel.config().unwrap().settings().revision;
        for value in [0, 60001] {
            assert_eq!(
                run(
                    &mut channel,
                    Action::Set {
                        revision: revision.clone(),
                        value
                    }
                )
                .reply
                .unwrap_err(),
                Error::Invalid
            );
        }
        assert_eq!(
            run(
                &mut channel,
                Action::Select {
                    revision: revision.clone(),
                    index: 2
                }
            )
            .reply
            .unwrap_err(),
            Error::Invalid
        );
        assert_eq!(
            run(
                &mut channel,
                Action::Select {
                    revision: "stale".into(),
                    index: 0
                }
            )
            .reply
            .unwrap_err(),
            Error::Conflict
        );
        run(
            &mut channel,
            Action::Set {
                revision,
                value: 800,
            },
        )
        .reply
        .unwrap();
        drop(channel);
        assert!(writes.is_empty());
    }
    #[test]
    fn partial_write_reports_failure_and_observed_dpi() {
        let mut writes = vec![];
        let mut channel = mock(&mut writes, true);
        let revision = channel.config().unwrap().settings().revision;
        let outcome = run(
            &mut channel,
            Action::Set {
                revision,
                value: 810,
            },
        );
        assert_eq!(outcome.reply.unwrap_err(), Error::Unconfirmed);
        let update = outcome.observation.unwrap();
        assert_eq!(update.dpi, Patch::Set(810));
        assert_eq!(update.level, Patch::Omitted);
        assert!(channel.config().unwrap().settings().split);
    }
    #[test]
    fn retirement_between_axis_writes_stops_io() {
        let mut writes = vec![];
        let mut device = mock(&mut writes, false);
        let revision = device.config().unwrap().settings().revision;
        let mut lease = Some(Arc::new(()));
        let (request, _rx) = Request::new(DeviceCommand::Dpi(Action::Inspect));
        let guard = Guard {
            telemetry: &Default::default(),
            lease: Arc::downgrade(lease.as_ref().unwrap()),
            deadline: request.deadline,
            started: &request.started,
            caller: &request.reply,
        };
        let mut channel = Channel(|packet: &[u8]| {
            let reply = (device.0)(packet);
            if packet[2] == WRITE {
                lease.take();
                return Ok([0; 33]);
            }
            reply
        });
        let outcome = channel.execute(
            Action::Set {
                revision,
                value: 810,
            },
            &guard,
        );
        assert_eq!(outcome.unwrap_err(), Error::Unconfirmed);
        drop(device);
        assert_eq!(writes.len(), 1);
    }

    #[test]
    fn physical_switch_after_active_read_cancels_before_first_write() {
        for changed in [PROFILE, 0xc98] {
            let mut writes = vec![];
            let mut device = mock(&mut writes, false);
            let revision = device.config().unwrap().settings().revision;
            let mut read_stage = false;
            let mut channel = Channel(|packet: &[u8]| {
                let mut response = (device.0)(packet)?;
                let address = u16::from_le_bytes([packet[4], packet[5]]);
                if read_stage && address == changed {
                    response[4] = 0;
                }
                read_stage |= address == 0xc98;
                Ok(response)
            });
            let result = run(
                &mut channel,
                Action::Set {
                    revision,
                    value: 810,
                },
            );
            assert_eq!(result.reply.unwrap_err(), Error::Conflict);
            drop(device);
            assert!(writes.is_empty());
        }
    }

    #[test]
    fn report_switch_with_same_dpi_prevents_write() {
        let mut writes = vec![];
        let mut device = mock(&mut writes, false);
        let config = device.config().unwrap();
        let telemetry = Telemetry::default();
        let mut report = config.reading();
        telemetry.lock().record(report);
        let mut channel = Channel(|packet: &[u8]| {
            report.stage = 0;
            telemetry.lock().record(report);
            (device.0)(packet)
        });
        let action = Action::Set {
            revision: config.settings().revision,
            value: 810,
        };
        assert_eq!(
            channel.apply(action, &telemetry).unwrap_err(),
            Error::Conflict
        );
        drop(device);
        assert!(writes.is_empty());
    }

    #[test]
    fn lost_final_ack_uses_first_complete_readback() {
        let mut writes = vec![];
        let mut device = mock(&mut writes, false);
        let revision = device.config().unwrap().settings().revision;
        let mut reads = None;
        let mut channel = Channel(|packet: &[u8]| {
            if let Some(n) = &mut reads {
                *n += 1;
                if *n > 6 {
                    return Err(Error::Io);
                }
            }
            let response = (device.0)(packet);
            if packet[2] == WRITE && packet[4] == 0xca {
                reads = Some(0);
                return Err(Error::Io);
            }
            response
        });
        let result = run(
            &mut channel,
            Action::Set {
                revision,
                value: 810,
            },
        );
        assert!(result.reply.is_ok());
        assert_eq!(result.observation.unwrap().dpi, Patch::Set(810));
        assert_eq!(reads, Some(6));
        drop(device);
        assert_eq!(writes.len(), 2);
    }

    #[test]
    fn physical_switch_after_x_stops_y_and_keeps_new_stage() {
        let mut writes = vec![];
        let mut device = mock(&mut writes, false);
        let initial = device.config().unwrap();
        let telemetry = Telemetry::default();
        telemetry.lock().record(initial.reading());
        let mut switched = false;
        let mut channel = Channel(|packet: &[u8]| {
            let result = (device.0)(packet);
            if packet[2] == WRITE {
                switched = true;
                telemetry.lock().record(Reading {
                    stage: 0,
                    profile: 1,
                    axes: [400; 2],
                });
                return Ok([1; 33]);
            }
            let mut reply = result?;
            if switched && packet[4] == 0x98 {
                reply[4] = 0;
            }
            Ok(reply)
        });
        let action = Action::Set {
            revision: initial.settings().revision,
            value: 810,
        };
        let result = channel.apply(action, &telemetry).unwrap();
        assert_eq!(result.error, Some(Error::Unconfirmed));
        assert_eq!(result.reading.stage, 0);
        assert_eq!(result.reading.axes, [400, 400]);
        drop(device);
        assert_eq!(writes.len(), 1);
    }

    #[test]
    fn reports_of_the_edit_itself_do_not_abort_the_second_axis() {
        for axes in [[810, 800], [810, 810]] {
            let mut writes = vec![];
            let mut device = mock(&mut writes, false);
            let initial = device.config().unwrap();
            let telemetry = Telemetry::default();
            telemetry.lock().record(initial.reading());
            let mut channel = Channel(|packet: &[u8]| {
                if packet[2] == WRITE && packet[4] == 0x8a {
                    telemetry.lock().record(Reading {
                        axes,
                        ..initial.reading()
                    });
                }
                (device.0)(packet)
            });
            let action = Action::Set {
                revision: initial.settings().revision,
                value: 810,
            };
            let result = channel.apply(action, &telemetry).unwrap();
            assert_eq!(result.error, None);
            assert_eq!(result.reading.axes, [810, 810]);
            drop(device);
            assert_eq!(writes.len(), 2);
        }
    }
}
