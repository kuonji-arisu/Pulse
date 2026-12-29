use super::{Acquisition, Adapter, Capability, DeviceInfo, DeviceUpdate, Patch};
use crate::{
    acquisition::{Exchange, Policy, Query},
    core::ChargingSupport,
    protocols::compx,
};

// USB PID, mouse MID within CID 1, display name. Receiver PIDs are shared.
const MODELS: &[(u16, u8, &str)] = &[
    (0x11e3, 7, "ATK F1 V2 Extreme"),
    (0x11e4, 8, "ATK F1 V2 Ultimate"),
    (0x11ed, 12, "ATK F1 V2 Ultra Max"),
    (0x11f0, 13, "ATK F1 V2 Leviatán"),
    (0x126e, 33, "ATK F1 V2 Ultra Max"),
];
pub(super) fn probe(info: &DeviceInfo) -> Option<Adapter> {
    identify(
        info.vendor_id(),
        info.product_id(),
        info.usage_page(),
        info.usage(),
    )
}

pub(crate) fn identify(vid: u16, pid: u16, page: u16, usage: u16) -> Option<Adapter> {
    // Windows exposes report 8 on a separate top-level collection.
    if (vid, page, usage) != (0x373b, 0xff02, 2) {
        return None;
    }
    let wireless = matches!(pid, 0x11d9 | 0x1278);
    let name = if wireless {
        "ATK 8K Receiver"
    } else {
        MODELS.iter().find(|m| m.0 == pid)?.2
    };
    Some(Adapter {
        model: if wireless {
            "atk-8k-dongle-l"
        } else {
            "atk-f1-v2"
        },
        name,
        manufacturer: "ATK",
        kind: "mouse",
        acquisition: Acquisition {
            stream: None,
            query: Some(Query {
                run: if wireless { receiver } else { wired },
                buffer_size: compx::SIZE,
                timeout_ms: 350,
                max_reads: 4,
            }),
            policy: Policy {
                on_connect: true,
                on_refresh: true,
                interval: Some(if wireless { 180 } else { 30 }),
            },
        },
        execute: None,
        capabilities: &[Capability::Battery {
            read: true,
            charging: ChargingSupport::Supported,
        }],
    })
}

fn receiver(exchange: &mut Exchange<'_>) -> Option<DeviceUpdate> {
    if !compx::online(exchange)? {
        return None;
    }
    let name = match compx::model(exchange) {
        Some((1, mid)) => MODELS.iter().find(|m| m.1 == mid).map(|m| m.2),
        _ => None,
    };
    // A receiver can be paired with a different model. Never infer F1 from its PID.
    let mut update = power(exchange, "2.4 GHz")?;
    update.display_name = Some(name.unwrap_or("ATK 8K Mouse"));
    Some(update)
}

fn wired(exchange: &mut Exchange<'_>) -> Option<DeviceUpdate> {
    power(exchange, "USB")
}

fn power(exchange: &mut Exchange<'_>, link: &'static str) -> Option<DeviceUpdate> {
    let (level, charging) = compx::battery(exchange)?;
    Some(DeviceUpdate {
        level: Patch::Set(level),
        charging: Patch::Set(charging),
        link: Some(link),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_report_eight_collection_and_known_products() {
        for (vid, pid, page, usage) in [
            (0x373b, 0x11d9, 0xff04, 2),
            (0x373b, 0x11d9, 0xff02, 1),
            (0x373b, 0x11b6, 0xff02, 2),
            (0x391d, 0x11d9, 0xff02, 2),
        ] {
            assert!(identify(vid, pid, page, usage).is_none());
        }
        for &(pid, _, name) in MODELS {
            let adapter = identify(0x373b, pid, 0xff02, 2).unwrap();
            assert_eq!(adapter.name, name);
            assert!(adapter.execute.is_none());
            let update = adapter
                .acquisition
                .exchange(
                    |p| {
                        assert_eq!(p[1], 4);
                        Some(p.len())
                    },
                    |buf, _| {
                        buf.copy_from_slice(&[
                            8, 4, 0, 0, 0, 2, 64, 1, 0x10, 0x60, 0, 0, 0, 0, 0, 0, 0x96,
                        ]);
                        Some(17)
                    },
                    |_| panic!(),
                )
                .unwrap();
            assert_eq!(
                (update.link, update.level, update.charging),
                (Some("USB"), Patch::Set(64), Patch::Set(true))
            );
        }
    }
    #[test]
    fn offline_receiver_stops_before_querying_the_mouse() {
        let update = receiver(&mut |p, accept| {
            assert_eq!(p[1], 3);
            let offline = [
                8, 3, 0, 0, 0, 1, 0, 0x51, 0x48, 0x4a, 0, 0, 0, 0, 0, 0, 0x66,
            ];
            assert!(accept(&offline));
            Some(offline.to_vec())
        });
        assert!(update.is_none());
    }
}
