pub(crate) mod atk_f1_v2;
pub(crate) mod g87_v2;
pub(crate) mod vt3s_pro_v2;
use crate::core::{
    state::{DeviceUpdate, Patch},
    Capability, Profile,
};
use crate::{
    command::{DeviceCommand, Guard, Outcome},
    features::Observations,
};
use hidapi::DeviceInfo;
pub type Handler =
    fn(&hidapi::HidApi, &DeviceInfo, DeviceCommand, &Guard, &Observations) -> Outcome;
use crate::acquisition::Acquisition;
#[derive(Clone, Copy)]
pub enum CommandChannel {
    Shared(Handler),
    Independent(Handler),
}

#[derive(Clone, Copy)]
pub struct Adapter {
    pub model: &'static str,
    pub name: &'static str,
    pub kind: &'static str,
    pub manufacturer: &'static str,
    pub acquisition: Acquisition,
    pub execute: Option<CommandChannel>,
    pub capabilities: &'static [Capability],
}
type Probe = fn(&DeviceInfo) -> Option<Adapter>;
const PROBES: &[Probe] = &[vt3s_pro_v2::probe, g87_v2::probe, atk_f1_v2::probe];

pub fn identify(info: &DeviceInfo) -> Option<Adapter> {
    PROBES
        .iter()
        .find_map(|probe| probe(info))
        .filter(Adapter::valid_channels)
}

impl Adapter {
    fn valid_channels(&self) -> bool {
        // A stream owns the reader continuously. Shared commands currently run only between queries.
        !(self.acquisition.stream.is_some()
            && matches!(self.execute, Some(CommandChannel::Shared(_))))
    }
    pub fn profile(self) -> Profile {
        let poll_seconds = self.acquisition.policy.interval;
        Profile {
            capabilities: self.capabilities,
            model: self.model,
            name: self.name,
            kind: self.kind,
            manufacturer: self.manufacturer,
            poll_seconds,
            freshness_seconds: poll_seconds.map_or(90, |s| s + 30),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn channel_matrix() {
        let keyboard = g87_v2::profile(0x3033).unwrap();
        let mouse = vt3s_pro_v2::WIRELESS;
        for (stream, query) in [(true, false), (false, true), (true, true)] {
            for execute in [None, keyboard.execute, mouse.execute] {
                let mut adapter = keyboard;
                adapter.execute = execute;
                if stream {
                    adapter.acquisition.stream = mouse.acquisition.stream;
                }
                if !query {
                    adapter.acquisition.query = None;
                }
                assert_eq!(
                    adapter.valid_channels(),
                    !stream || !matches!(execute, Some(CommandChannel::Shared(_)))
                );
            }
        }
    }
    #[test]
    #[ignore]
    fn hardware() {
        let api = hidapi::HidApi::new().unwrap();
        let mut found = 0;
        for info in api.device_list() {
            let Some(adapter) = identify(info) else {
                continue;
            };
            let dev = info.open_device(&api).unwrap();
            let value = match adapter.acquisition.stream {
                None => adapter.acquisition.exchange(
                    |b| dev.write(b).ok(),
                    |b, t| dev.read_timeout(b, t).ok(),
                    |_| true,
                ),
                Some(parse) => {
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(35);
                    let mut b = [0; 256];
                    let mut ignored = 0;
                    loop {
                        let ms = deadline
                            .saturating_duration_since(std::time::Instant::now())
                            .as_millis() as i32;
                        assert!(
                            ms > 0,
                            "{} timed out after {ignored} unrelated reports",
                            adapter.name
                        );
                        let n = dev.read_timeout(&mut b, ms).unwrap();
                        if n > 0 {
                            if let Some(update) = parse(&b[..n]) {
                                break Some(update);
                            }
                            ignored += 1;
                        }
                    }
                }
            };
            println!("{} {:?}", adapter.name, value);
            assert!(value.is_some());
            found += 1;
        }
        assert!(found > 0);
    }
}
