use super::{Adapter, Capability, DeviceInfo, DeviceUpdate, Mode, Patch};
use crate::protocols::status07;
pub(crate) const ADAPTER: Adapter = Adapter {
    // Keep the original identifier for existing device keys.
    model: "rapoo-v3-pro",
    name: "Rapoo VT3S Pro V2",
    kind: "mouse",
    manufacturer: "Rapoo",
    mode: Mode::Stream(parse),
    capabilities: &[
        Capability::Battery {
            read: true,
            charging: crate::core::ChargingSupport::Supported,
        },
        Capability::Dpi {
            read: true,
            write: false,
        },
    ],
};
pub(super) fn probe(d: &DeviceInfo) -> Option<Adapter> {
    (d.vendor_id() == 0x24ae
        && matches!(d.product_id(), 0x14a6 | 0x46a6)
        && d.usage_page() == 0xff00
        && d.usage() == 2)
        .then_some(ADAPTER)
}

fn parse(bytes: &[u8]) -> Option<DeviceUpdate> {
    let status = status07::parse(bytes)?;
    Some(DeviceUpdate {
        level: Patch::Set(status.level),
        charging: Patch::Set(status.charging),
        dpi: Patch::Set(status.dpi),
        link: Some(match status.link {
            0 => "2.4 GHz",
            1 => "蓝牙",
            2 => "USB",
            _ => "接收器",
        }),
        ..DeviceUpdate::default()
    })
}

#[test]
fn maps_wire_status_to_device_reading() {
    let mut bytes = [0; 19];
    bytes[..9].copy_from_slice(&[7, 64, 1, 32, 3, 32, 3, 1, 0]);
    let r = parse(&bytes).unwrap();
    assert_eq!(
        (r.level, r.dpi, r.link, r.charging),
        (
            Patch::Set(0),
            Patch::Set(800),
            Some("2.4 GHz"),
            Patch::Set(false)
        )
    );
    bytes[1] = 2;
    bytes[7] = 2;
    let r = parse(&bytes).unwrap();
    assert_eq!(r.charging, Patch::Set(true));
    assert_eq!(r.link, Some("USB"));
}
