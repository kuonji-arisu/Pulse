use crate::{
    core::{identity::DeviceId, state::Connection, Capability, ChargingSupport, Device},
    settings::Preferences,
};
use std::{
    collections::HashMap,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri_winrt_notification::Toast;

enum Delivery {
    Sent,
    Failed {
        attempts: usize,
        retry: Option<Instant>,
    },
}
#[derive(Default)]
pub struct Alerts {
    deliveries: HashMap<DeviceId, Delivery>,
}

impl Alerts {
    pub fn failed(&self, id: &DeviceId) -> bool {
        matches!(self.deliveries.get(id), Some(Delivery::Failed { .. }))
    }

    pub fn update(&mut self, devices: &[Device], prefs: Preferences) -> Option<Instant> {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.evaluate(devices, prefs, time, Instant::now(), |device, level| {
            // Portable builds have no registered Windows shortcut.
            Toast::new(Toast::POWERSHELL_APP_ID)
                .title("Pulse · 低电量提醒")
                .text1(&format!("{} 剩余电量 {}%", device.profile.name, level))
                .show()
                .map_err(|e| eprintln!("Notification failed: {e}"))
                .is_ok()
        })
    }

    // One coordinator owns this service and calls the sender synchronously.
    pub(crate) fn evaluate(
        &mut self,
        devices: &[Device],
        prefs: Preferences,
        time: u64,
        now: Instant,
        mut send: impl FnMut(&Device, u8) -> bool,
    ) -> Option<Instant> {
        self.deliveries
            .retain(|id, _| devices.iter().any(|d| d.id == *id));
        let mut next: Option<Instant> = None;
        for d in devices {
            let ttl = d.profile.poll_seconds.map_or(90, |s| s + 30);
            let fresh = |t: u64| time.abs_diff(t) <= ttl;
            let Some(level) = d.samples.level.filter(|s| fresh(s.time)) else {
                continue;
            };
            if d.connection != Connection::Reporting {
                continue;
            }
            if level.value > prefs.threshold {
                self.deliveries.remove(&d.id);
                continue;
            }
            if !prefs.enabled {
                continue;
            }
            let support = d
                .profile
                .capabilities
                .iter()
                .find_map(|c| match c {
                    Capability::Battery {
                        read: true,
                        charging,
                    } => Some(*charging),
                    _ => None,
                })
                .unwrap_or(ChargingSupport::Unknown);
            let discharging = d
                .samples
                .charging
                .is_some_and(|s| fresh(s.time) && !s.value);
            let eligible = support == ChargingSupport::Unsupported
                || (support == ChargingSupport::Supported && discharging);
            if !eligible {
                continue;
            }
            let attempts = match self.deliveries.get(&d.id) {
                Some(Delivery::Sent | Delivery::Failed { retry: None, .. }) => continue,
                Some(Delivery::Failed {
                    attempts,
                    retry: Some(at),
                }) if now >= *at => *attempts,
                Some(Delivery::Failed {
                    retry: Some(at), ..
                }) => {
                    next = Some(next.map_or(*at, |t| t.min(*at)));
                    continue;
                }
                None => 0,
            };
            let outcome = if send(d, level.value) {
                Delivery::Sent
            } else {
                let retry = [30, 60, 120]
                    .get(attempts)
                    .map(|s| now + Duration::from_secs(*s));
                if let Some(at) = retry {
                    next = Some(next.map_or(at, |t| t.min(at)))
                }
                Delivery::Failed {
                    attempts: attempts + 1,
                    retry,
                }
            };
            self.deliveries.insert(d.id.clone(), outcome);
        }
        next
    }
}
