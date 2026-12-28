use super::{Adapter, Capability, DeviceInfo, DeviceUpdate, Mode, Patch};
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
    let mode = match pid {
        0x2015 => Mode::Poll {
            seconds: 30,
            request: glw::request,
            parse: |bytes| parse(bytes, "USB"),
        },
        0x3033 => Mode::Poll {
            seconds: 180,
            request: glw::request,
            parse: |bytes| parse(bytes, "2.4 GHz"),
        },
        _ => return None,
    };
    Some(Adapter {
        model: "mchose-g87-v2",
        name: "MCHOSE G87 V2",
        kind: "keyboard",
        manufacturer: "MCHOSE",
        mode,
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
