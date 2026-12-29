use super::{Acquisition, Adapter, Capability, DeviceInfo, DeviceUpdate, Patch};
use crate::protocols::glw;
pub(super) fn probe(d: &DeviceInfo) -> Option<Adapter> {
    if d.vendor_id() != 0x3837
        || d.usage_page() != 1
        || d.usage() != 0
        || !d.product_string()?.contains("G87")
    {
        return None;
    }
    profile(d.product_id())
}
pub(crate) fn profile(pid: u16) -> Option<Adapter> {
    use crate::acquisition::{Parser, Policy, Query};
    let (seconds, parse): (u64, Parser) = match pid {
        0x2015 => (30, |bytes| parse(bytes, "USB")),
        0x3033 => (180, |bytes| parse(bytes, "2.4 GHz")),
        _ => return None,
    };
    const REQUEST: [u8; 65] = glw::request();
    let acquisition = Acquisition {
        stream: None,
        query: Some(Query {
            request: &REQUEST,
            parse,
            buffer_size: 65,
            timeout_ms: 700,
            max_reads: 4,
        }),
        policy: Policy {
            on_connect: true,
            on_refresh: true,
            interval: Some(seconds),
        },
    };
    Some(Adapter {
        model: "mchose-g87-v2",
        name: "MCHOSE G87 V2",
        kind: "keyboard",
        manufacturer: "MCHOSE",
        acquisition,
        execute: None,
        capabilities: &[Capability::Battery {
            read: true,
            charging: crate::core::ChargingSupport::Supported,
        }],
    })
}

fn parse(bytes: &[u8], link: &'static str) -> Option<DeviceUpdate> {
    let battery = glw::parse(bytes)?;
    Some(DeviceUpdate {
        level: Patch::Set(battery.level),
        charging: Patch::Set(battery.charging),
        link: Some(link),
        ..Default::default()
    })
}
