//! VT_nrf54L receiver, Windows HID collections. See docs/vt3s-pro-v2.md.
use crate::{
    command::{CommandError as Error, Guard},
    features::dpi::{Action, EditBase, Reading, Settings, Value},
    features::Observations as Telemetry,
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

fn exchange(
    send: &impl Fn(&[u8], usize) -> Result<()>,
    feature: &impl Fn(u8) -> Result<[u8; 33]>,
    packet: &[u8],
    guard: &Guard,
) -> Result<[u8; 33]> {
    send(packet, 33)?;
    for _ in 0..5 {
        guard.check()?;
        std::thread::sleep(Duration::from_millis(15));
        guard.check()?;
        // On this receiver, the ACK replaces the feature ID.
        let b = feature(FEATURE)?;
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
    fn write(&mut self, address: u16, data: &[u8]) -> Result<bool> {
        let [lo, hi] = address.to_le_bytes();
        let mut packet = vec![OUTPUT, RECEIVER, WRITE, data.len() as u8, lo, hi, 0, 0];
        packet.extend(data);
        match (self.0)(&packet) {
            Ok(_) => Ok(true),
            Err(Error::Io | Error::Busy) => Ok(false),
            Err(e) => Err(e),
        }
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
            base: EditBase {
                changed_seq: 0,
                config_token: format!("{:016x}", hash.finish()),
            },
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
            sampled_at: crate::core::observation::timestamp(),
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
pub fn execute(
    send: impl Fn(&[u8], usize) -> Result<()>,
    feature: impl Fn(u8) -> Result<[u8; 33]>,
    action: Action,
    guard: &Guard,
    telemetry: &Telemetry,
) -> Result<Readback> {
    Channel(|packet: &[u8]| exchange(&send, &feature, packet, guard))
        .execute(action, guard, telemetry)
}
impl<F: FnMut(&[u8]) -> Result<[u8; 33]>> Channel<F> {
    fn execute(
        &mut self,
        action: Action,
        guard: &Guard,
        telemetry: &Telemetry,
    ) -> Result<Readback> {
        let mut first = action.base().map(|base| base.changed_seq);
        let operation = action.operation();
        let checkpoint = std::cell::Cell::new(None);
        let mut guarded = Channel(|packet: &[u8]| {
            if packet[2] == WRITE {
                let state = telemetry.lock();
                if !state.available.contains(&operation) {
                    return Err(Error::Unavailable);
                }
                if first.take().is_some_and(|seq| seq != state.dpi.changed_seq) {
                    return Err(Error::Conflict);
                }
                guard.before_write()?;
                // A dispatched write invalidates the previous readback even if its ACK is lost.
                checkpoint.set(None);
            } else {
                guard.check()?;
            }
            (self.0)(packet)
        });
        guarded
            .apply(action, telemetry, &checkpoint)
            .or_else(|error| {
                if let Some(mut verified) = checkpoint.take() {
                    verified.error = Some(Error::Unconfirmed);
                    return Ok(verified);
                }
                Err(if guard.write_started() {
                    Error::Unconfirmed
                } else {
                    error
                })
            })
    }
    fn check_target(&mut self, config: &Config, stamp: Stamp, telemetry: &Telemetry) -> Result<()> {
        let reading = config.reading();
        if self.read(PROFILE, 1)?[4] != reading.profile
            || self.read(config.base + CURRENT, 1)?[4] != reading.stage
            || telemetry
                .lock()
                .dpi
                .conflicts(stamp.sequence, Value::Active(reading))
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

    fn apply(
        &mut self,
        action: Action,
        telemetry: &Telemetry,
        checkpoint: &std::cell::Cell<Option<Readback>>,
    ) -> Result<Readback> {
        let stamp = Stamp::begin(telemetry);
        let mut expected = self.config()?;
        let current = expected.settings();
        match action {
            Action::Inspect => return Ok(expected.observed(stamp, None)),
            Action::Set { base, .. } | Action::Select { base, .. }
                if base.config_token != current.base.config_token =>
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
                self.write(expected.base + CURRENT, &[index])?;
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
                let original = expected.reading();
                let offset = expected.base + 2 * u16::from(expected.active);
                for (axis, address) in [X, Y].into_iter().enumerate() {
                    if old[axis] == value {
                        continue;
                    }
                    if axis == 1 && old[0] != value {
                        let latest = telemetry.lock();
                        let mut target = expected.reading();
                        target.axes = [value; 2];
                        if latest
                            .dpi
                            .conflicts(stamp.sequence, Value::Active(expected.reading()))
                            && latest.dpi.value != Some(Value::Active(target))
                            && latest.dpi.value != Some(Value::Active(original))
                        {
                            drop(latest);
                            let mut actual = self.verify(&expected, telemetry)?;
                            actual.error = Some(Error::Unconfirmed);
                            return Ok(actual);
                        }
                    }
                    expected.stages[index][axis] = value;
                    let ack = self.write(offset + address, &value.to_le_bytes())?;
                    if !ack && axis == 0 && old[1] != value {
                        // Confirm X before attempting Y. The last write always uses final verification.
                        let verified = self.verify(&expected, telemetry)?;
                        if verified.error.is_some() {
                            return Ok(verified);
                        }
                        checkpoint.set(Some(verified));
                    }
                }
                let verified = self.verify(&expected, telemetry)?;
                let intermediate = Reading {
                    axes: [value, old[1]],
                    ..original
                };
                let ambiguous = {
                    let latest = telemetry.lock();
                    latest
                        .dpi
                        .conflicts(verified.sequence, Value::Active(verified.reading))
                        && (latest.dpi.value == Some(Value::Active(original))
                            || latest.dpi.value == Some(Value::Active(intermediate)))
                };
                // Only a delayed pre-edit or X-only report justifies one additional read.
                if verified.error.is_none() && ambiguous {
                    return self.verify(&expected, telemetry);
                }
                return Ok(verified);
            }
        }
        self.verify(&expected, telemetry)
    }
}
#[cfg(test)]
mod tests;
