use super::{Acquisition, Adapter, Capability, DeviceInfo, DeviceUpdate, Patch};
use crate::{
    acquisition::Exchange,
    command::{CommandError as Error, DeviceCommand, Guard, Outcome, Response},
    features::{lighting::OPERATIONS, Observations},
    protocols::glw,
};
pub(super) fn probe(d: &DeviceInfo) -> Option<Adapter> {
    if d.vendor_id() != 0x3837
        || d.usage_page() != 1
        || d.usage() != 0
        || !d.product_string()?.contains(if d.product_id() == 0x2015 {
            "G87"
        } else {
            "G87 V2"
        })
    {
        return None;
    }
    profile(d.product_id())
}
pub(crate) fn profile(pid: u16) -> Option<Adapter> {
    use crate::acquisition::{Policy, Query};
    let (seconds, run): (u64, fn(&mut Exchange<'_>) -> Option<DeviceUpdate>) = match pid {
        0x2015 => (30, |bytes| parse(bytes, "USB")),
        0x3033 => (180, |bytes| parse(bytes, "2.4 GHz")),
        _ => return None,
    };

    let acquisition = Acquisition {
        stream: None,
        query: Some(Query {
            run,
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
        execute: Some(super::CommandChannel::Shared(
            |api, info, cmd, guard, obs| {
                if probe(info).is_none() {
                    return Error::Unavailable.into();
                }
                let Ok(dev) = info.open_device(api) else {
                    return Error::Busy.into();
                };
                execute(&dev, cmd, guard, obs).unwrap_or_else(Outcome::from)
            },
        )),
        capabilities: &[
            Capability::Battery {
                read: true,
                charging: crate::core::ChargingSupport::Supported,
            },
            Capability::Lighting {
                operations: OPERATIONS,
            },
        ],
    })
}

fn parse(exchange: &mut Exchange<'_>, link: &'static str) -> Option<DeviceUpdate> {
    // Battery telemetry is global even if the profile order is unavailable.
    let profile = glw::profile(exchange);
    let c = glw::config(exchange, profile.unwrap_or(0))?;
    let editable = profile.is_some() && c.valid_lighting();
    Some(DeviceUpdate {
        level: Patch::Set(c.level),
        charging: Patch::Set(c.charging),
        lighting: if editable {
            Patch::Set(c.lighting)
        } else {
            Patch::Omitted
        },
        available: Some(if editable { OPERATIONS } else { &[] }),
        link: Some(link),
        ..Default::default()
    })
}
fn execute(
    dev: &hidapi::HidDevice,
    cmd: DeviceCommand,
    g: &Guard,
    obs: &Observations,
) -> Result<Outcome, Error> {
    let mut exchange = |packet: &[u8], accept: &dyn Fn(&[u8]) -> bool| {
        g.check().ok()?;
        if dev.write(packet).ok()? != packet.len() {
            return None;
        }
        for _ in 0..4 {
            g.check().ok()?;
            let mut b = [0; 65];
            let n = dev.read_timeout(&mut b, 700).ok()?;
            if n == 0 {
                break;
            }
            if accept(&b[..n]) {
                return Some(b[..n].to_vec());
            }
        }
        None
    };
    toggle(&mut exchange, cmd, g, obs)
}
pub(crate) fn toggle(
    exchange: &mut Exchange<'_>,
    cmd: DeviceCommand,
    g: &Guard,
    obs: &Observations,
) -> Result<Outcome, Error> {
    let DeviceCommand::SetLight(action) = &cmd else {
        return Err(Error::Unavailable);
    };
    let previous = obs.lock().lighting.value.ok_or(Error::Unavailable)?;
    let profile = glw::profile(exchange).ok_or(Error::Io)?;
    let current = glw::config(exchange, profile).ok_or(Error::Io)?;
    if !current.valid_lighting() {
        return Err(Error::Invalid);
    }
    let result = |c: glw::Config, reply| Outcome {
        reply,
        sequence: obs.sequence(),
        sampled_at: crate::core::observation::timestamp(),
        observation: Some(DeviceUpdate {
            lighting: Patch::Set(c.lighting),
            ..Default::default()
        }),
    };
    if current.lighting != previous {
        return Ok(result(current, Err(Error::Conflict)));
    }
    let target = previous.target(action.enabled, &obs.lock().brightness);
    if target == previous {
        return Ok(result(current, Ok(Response::Light(target.into()))));
    }
    if glw::profile(exchange).ok_or(Error::Io)? != profile {
        return Err(Error::Conflict);
    }
    let latest = glw::config(exchange, profile).ok_or(Error::Io)?;
    if !latest.valid_lighting() {
        return Err(Error::Invalid);
    }
    if !latest.same_lighting_region(&current) {
        return Ok(result(latest, Err(Error::Conflict)));
    }
    let packet = latest.brightness_packet(target);
    {
        let state = obs.lock();
        cmd.check(&state)?;
        g.before_write()?;
    }
    let _ack = exchange(&packet, &|b| glw::matches(&packet, b));
    let actual = glw::config(exchange, profile).ok_or(Error::Unconfirmed)?;
    if !actual.valid_lighting() || glw::profile(exchange) != Some(profile) {
        return Err(Error::Unconfirmed);
    }
    let reply = if actual.lighting == target && actual.raw[10..25] == latest.raw[10..25] {
        Ok(Response::Light(target.into()))
    } else {
        Err(Error::Unconfirmed)
    };
    Ok(result(actual, reply))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{command::Request, features::lighting::Lighting};
    use std::sync::Arc;

    #[test]
    fn failed_profile_recheck_is_io_before_write_and_unconfirmed_after() {
        for (failed_read, expected) in [(2, Error::Io), (3, Error::Unconfirmed)] {
            for corrupt in [false, true] {
                let lease = Arc::new(());
                let (request, _rx) =
                    Request::new(DeviceCommand::SetLight(crate::features::lighting::Toggle {
                        enabled: true,
                        changed_seq: 1,
                    }));
                let guard = Guard {
                    lease: Arc::downgrade(&lease),
                    deadline: request.deadline,
                    started: &request.started,
                    caller: &request.reply,
                };
                let observations = Observations::default();
                let mut config = [0; 64];
                config[..5].copy_from_slice(&[170, 5, 0, 56, 56]);
                let mut reads = 0;
                let mut writes = 0;
                let mut exchange = |p: &[u8], accept: &dyn Fn(&[u8]) -> bool| {
                    let reply = match p[2] {
                        4 => {
                            let mut b = glw::base_reply();
                            reads += 1;
                            if reads == failed_read {
                                if !corrupt {
                                    return None;
                                }
                                b[3] ^= 1;
                            }
                            b
                        }
                        5 => config,
                        6 => {
                            writes += 1;
                            return None;
                        }
                        _ => panic!(),
                    };
                    accept(&reply).then(|| reply.to_vec())
                };
                let mut initial = DeviceUpdate {
                    lighting: Patch::Set(Lighting {
                        profile: 0,
                        effects: [0, 0],
                        backlight: 0,
                        indicator: 0,
                    }),
                    available: Some(OPERATIONS),
                    ..Default::default()
                };
                initial.accept(&mut observations.lock(), 1);
                let outcome = toggle(&mut exchange, request.command, &guard, &observations)
                    .unwrap_or_else(Outcome::from);
                assert_eq!(outcome.reply.unwrap_err(), expected);
                assert_eq!(writes, usize::from(failed_read == 3));
            }
        }
    }

    #[test]
    fn profile_switch_mismatch_and_ack_loss() {
        for (switched, ignored, external) in [
            (false, false, None),
            (false, true, None),
            (true, false, None),
        ]
        .into_iter()
        .chain([8, 9, 15, 24, 25, 32].map(|index| (false, false, Some(index))))
        {
            let conflict = switched || external.is_some_and(|i| i != 32);
            let initial = Lighting {
                profile: 1,
                effects: [0, 12],
                backlight: 65,
                indicator: 20,
            };
            let obs = Observations::default();
            let mut update = DeviceUpdate {
                lighting: Patch::Set(initial),
                available: Some(OPERATIONS),
                ..Default::default()
            };
            update.accept(&mut obs.lock(), 1);
            let command = serde_json::from_str(
                r#"{"kind":"setLight","action":{"enabled":false,"changedSeq":1}}"#,
            )
            .unwrap();
            let (r, _rx) = Request::new(command);
            let lease = Arc::new(());
            let guard = Guard {
                lease: Arc::downgrade(&lease),
                deadline: r.deadline,
                caller: &r.reply,
                started: &r.started,
            };
            let mut data = [0; 64];
            data[..7].copy_from_slice(&[170, 5, 0, 0, 56, 64, 0]);
            data[17] = 65;
            data[33] = 20;
            data[18..33].fill(12);
            let (mut writes, mut reads) = (0, 0);
            let mut exchange = |p: &[u8], accept: &dyn Fn(&[u8]) -> bool| {
                assert_eq!(p[4], p[5..].iter().copied().fold(0u8, u8::wrapping_add));
                let mut b = match p[2] {
                    4 => {
                        reads += 1;
                        if reads == 2 {
                            if let Some(i) = external {
                                data[8 + i] += 1;
                            }
                        }
                        let mut b = glw::base_reply();
                        if reads == 1 || !switched {
                            b.swap(10, 11)
                        }
                        b
                    }
                    5 => data,
                    6 => {
                        writes += 1;
                        assert_eq!(&p[5..9], &[17, 73, 0, 0]);
                        assert_eq!((p[9], p[25]), (0, 0));
                        assert_eq!(&p[10..25], &[12; 15]);
                        if !ignored {
                            data[17..34].copy_from_slice(&p[9..26]);
                        }
                        return None;
                    }
                    _ => panic!(),
                };
                b[3] = b[4..].iter().copied().fold(0u8, u8::wrapping_add);
                accept(&b).then(|| b.to_vec())
            };
            let result =
                toggle(&mut exchange, r.command, &guard, &obs).unwrap_or_else(Outcome::from);
            assert_eq!(writes, usize::from(!conflict));
            if conflict {
                assert_eq!(result.reply.unwrap_err(), Error::Conflict);
                continue;
            }
            if ignored {
                assert_eq!(result.reply.unwrap_err(), Error::Unconfirmed);
                assert_eq!(result.observation.unwrap().lighting, Patch::Set(initial));
                continue;
            }
            let Ok(Response::Light(off)) = result.reply else {
                panic!()
            };
            assert_eq!((off.lighting.backlight, off.lighting.indicator), (0, 0));
            assert_eq!(off.lighting.target(true, &obs.lock().brightness), initial);
        }
    }
}
