use super::{Acquisition, Adapter, Capability, DeviceInfo, DeviceUpdate, Patch};
use crate::{
    command::{CommandError, DeviceCommand, Outcome, Response},
    protocols::{nrf54, status07},
    reports::Reports,
};
const BATTERY: Capability = Capability::Battery {
    read: true,
    charging: crate::core::ChargingSupport::Supported,
};
pub(crate) const ADAPTER: Adapter = Adapter {
    // Keep the original identifier for existing device keys.
    model: "rapoo-v3-pro",
    name: "Rapoo VT3S Pro V2",
    kind: "mouse",
    manufacturer: "Rapoo",
    acquisition: Acquisition::listen(|bytes| {
        let mut u = parse(bytes)?;
        u.available = Some(&[]);
        Some(u)
    }),
    execute: None,
    capabilities: &[
        BATTERY,
        Capability::Dpi {
            current: true,
            operations: &[],
        },
    ],
};
pub(super) fn probe(d: &DeviceInfo) -> Option<Adapter> {
    (d.vendor_id() == 0x24ae
        && matches!(d.product_id(), 0x14a6 | 0x46a6)
        && d.usage_page() == 0xff00
        && d.usage() == 2)
        .then_some(if d.product_id() == 0x14a6 {
            WIRELESS
        } else {
            ADAPTER
        })
}

pub(crate) const WIRELESS: Adapter = Adapter {
    acquisition: Acquisition::listen(parse),
    execute: Some(super::CommandChannel::Independent(
        |api, info, command, guard, telemetry| {
            if probe(info).is_none() || info.product_id() != 0x14a6 {
                return CommandError::Unavailable.into();
            }
            let reports = match Reports::open(api, info, 14, 15) {
                Ok(r) => r,
                Err(e) => return e.into(),
            };
            match command {
                DeviceCommand::SetLight(_) => CommandError::Unavailable.into(),
                DeviceCommand::Dpi(action) => {
                    match nrf54::execute(
                        |p, n| reports.send(p, n),
                        |id| reports.feature(id),
                        action,
                        guard,
                        telemetry,
                    ) {
                        Ok(readback) => observed(readback),
                        Err(error) => error.into(),
                    }
                }
            }
        },
    )),
    capabilities: &[
        BATTERY,
        Capability::Dpi {
            current: true,
            operations: crate::features::dpi::EDITABLE,
        },
    ],
    ..ADAPTER
};

pub(crate) fn observed(readback: nrf54::Readback) -> Outcome {
    let settings = readback.settings;

    Outcome {
        sequence: readback.sequence,
        sampled_at: readback.sampled_at,
        observation: Some(DeviceUpdate {
            dpi: Patch::Set(crate::features::dpi::Value::Active(readback.reading)),
            ..Default::default()
        }),
        reply: match readback.error {
            Some(error) => Err(error),
            None => Ok(Response::Dpi(settings)),
        },
    }
}

fn parse(bytes: &[u8]) -> Option<DeviceUpdate> {
    let status = status07::parse(bytes)?;
    Some(DeviceUpdate {
        level: Patch::Set(status.level),
        charging: Patch::Set(status.charging),
        dpi: Patch::Set(crate::features::dpi::Value::Active(status.dpi)),
        available: Some(if status.link == 0 {
            crate::features::dpi::EDITABLE
        } else {
            &[]
        }),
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
            Patch::Set(crate::features::dpi::Value::Active(
                crate::features::dpi::Reading {
                    profile: 0,
                    stage: 1,
                    axes: [800, 800]
                }
            )),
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
