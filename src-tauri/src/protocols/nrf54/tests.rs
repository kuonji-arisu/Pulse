use super::*;
use crate::{
    adapters::vt3s_pro_v2::observed,
    command::{Outcome, Response},
    core::state::Patch,
};

fn connected() -> Telemetry {
    let t = Telemetry::default();
    t.lock().set_available(crate::features::dpi::EDITABLE);
    t
}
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
fn run(channel: &mut Channel<impl FnMut(&[u8]) -> Result<[u8; 33]>>, action: Action) -> Outcome {
    let lease = Arc::new(());
    let (request, _rx) = Request::new(DeviceCommand::Dpi(action));
    let guard = Guard {
        lease: Arc::downgrade(&lease),
        deadline: request.deadline,
        started: &request.started,
        caller: &request.reply,
    };
    let DeviceCommand::Dpi(action) = request.command else {
        panic!("expected DPI")
    };
    channel
        .execute(action, &guard, &connected())
        .map(observed)
        .unwrap_or_else(Outcome::from)
}
#[test]
fn edit_current_pair_and_select_existing_stage() {
    let mut writes = vec![];
    let mut channel = mock(&mut writes, false);
    let Response::Dpi(original) = run(&mut channel, Action::Inspect).reply.unwrap() else {
        panic!("expected DPI")
    };
    assert_eq!(original.stages, [400, 800]);
    let Response::Dpi(changed) = run(
        &mut channel,
        Action::Set {
            base: original.base,
            value: 1600,
        },
    )
    .reply
    .unwrap() else {
        panic!("expected DPI")
    };
    assert_eq!(changed.stages, [400, 1600]);
    assert!(!changed.split);
    let Response::Dpi(selected) = run(
        &mut channel,
        Action::Select {
            base: changed.base,
            index: 0,
        },
    )
    .reply
    .unwrap() else {
        panic!("expected DPI")
    };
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
    let base = channel.config().unwrap().settings().base;
    for value in [0, 60001] {
        assert_eq!(
            run(
                &mut channel,
                Action::Set {
                    base: base.clone(),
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
                base: base.clone(),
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
                base: EditBase {
                    changed_seq: 0,
                    config_token: "stale".into()
                },
                index: 0
            }
        )
        .reply
        .unwrap_err(),
        Error::Conflict
    );
    run(&mut channel, Action::Set { base, value: 800 })
        .reply
        .unwrap();
    drop(channel);
    assert!(writes.is_empty());
}
#[test]
fn partial_write_reports_failure_and_observed_dpi() {
    let mut writes = vec![];
    let mut channel = mock(&mut writes, true);
    let base = channel.config().unwrap().settings().base;
    let outcome = run(&mut channel, Action::Set { base, value: 810 });
    assert_eq!(outcome.reply.unwrap_err(), Error::Unconfirmed);
    let update = outcome.observation.unwrap();
    assert_eq!(
        update.dpi,
        Patch::Set(Value::Active(Reading {
            profile: 1,
            stage: 1,
            axes: [810, 800]
        }))
    );
    assert_eq!(update.level, Patch::Omitted);
    assert!(channel.config().unwrap().settings().split);
}
#[test]
fn retirement_between_axis_writes_stops_io() {
    let mut writes = vec![];
    let mut device = mock(&mut writes, false);
    let base = device.config().unwrap().settings().base;
    let mut lease = Some(Arc::new(()));
    let (request, _rx) = Request::new(DeviceCommand::Dpi(Action::Inspect));
    let guard = Guard {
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
    let outcome = channel.execute(Action::Set { base, value: 810 }, &guard, &connected());
    assert_eq!(outcome.unwrap_err(), Error::Unconfirmed);
    drop(device);
    assert_eq!(writes.len(), 1);
}

#[test]
fn physical_switch_after_active_read_cancels_before_first_write() {
    for changed in [PROFILE, 0xc98] {
        let mut writes = vec![];
        let mut device = mock(&mut writes, false);
        let base = device.config().unwrap().settings().base;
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
        let result = run(&mut channel, Action::Set { base, value: 810 });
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
    let telemetry = connected();
    let mut report = config.reading();
    telemetry.report(report);
    let mut channel = Channel(|packet: &[u8]| {
        report.stage = 0;
        telemetry.report(report);
        (device.0)(packet)
    });
    let action = Action::Set {
        base: config.settings().base,
        value: 810,
    };
    assert_eq!(
        channel
            .apply(action, &telemetry, &Default::default())
            .unwrap_err(),
        Error::Conflict
    );
    drop(device);
    assert!(writes.is_empty());
}

#[test]
fn lost_final_ack_uses_first_complete_readback() {
    let mut writes = vec![];
    let mut device = mock(&mut writes, false);
    let base = device.config().unwrap().settings().base;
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
    let result = run(&mut channel, Action::Set { base, value: 810 });
    assert!(result.reply.is_ok());
    assert_eq!(
        result.observation.unwrap().dpi,
        Patch::Set(Value::Active(Reading {
            profile: 1,
            stage: 1,
            axes: [810, 810]
        }))
    );
    assert_eq!(reads, Some(6));
    drop(device);
    assert_eq!(writes.len(), 2);
}

#[test]
fn physical_switch_after_x_stops_y_and_keeps_new_stage() {
    let mut writes = vec![];
    let mut device = mock(&mut writes, false);
    let initial = device.config().unwrap();
    let telemetry = connected();
    telemetry.report(initial.reading());
    let mut switched = false;
    let mut channel = Channel(|packet: &[u8]| {
        let result = (device.0)(packet);
        if packet[2] == WRITE {
            switched = true;
            telemetry.report(Reading {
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
        base: initial.settings().base,
        value: 810,
    };
    let result = channel
        .apply(action, &telemetry, &Default::default())
        .unwrap();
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
        let telemetry = connected();
        telemetry.report(initial.reading());
        let mut channel = Channel(|packet: &[u8]| {
            if packet[2] == WRITE && packet[4] == 0x8a {
                telemetry.report(Reading {
                    axes,
                    ..initial.reading()
                });
            }
            (device.0)(packet)
        });
        let action = Action::Set {
            base: initial.settings().base,
            value: 810,
        };
        let result = channel
            .apply(action, &telemetry, &Default::default())
            .unwrap();
        assert_eq!(result.error, None);
        assert_eq!(result.reading.axes, [810, 810]);
        drop(device);
        assert_eq!(writes.len(), 2);
    }
}

#[test]
fn delayed_axis_report_during_verification_allows_one_read_only_check() {
    for (stage, repeat, reads) in [(1, false, 12), (1, true, 12), (0, false, 6)] {
        let mut writes = vec![];
        let mut device = mock(&mut writes, false);
        let initial = device.config().unwrap();
        let telemetry = connected();
        telemetry.report(initial.reading());
        let mut final_reads = None;
        let mut channel = Channel(|packet: &[u8]| {
            if packet[2] == WRITE && packet[4] == 0xca {
                final_reads = Some(0);
            } else if let Some(count) = &mut final_reads {
                *count += 1;
                if *count == 1 || (repeat && *count == 7) {
                    telemetry.report(Reading {
                        axes: [810, 800],
                        stage,
                        ..initial.reading()
                    });
                }
            }
            (device.0)(packet)
        });
        let action = Action::Set {
            base: initial.settings().base,
            value: 810,
        };
        let verified = channel
            .apply(action, &telemetry, &Default::default())
            .unwrap();
        assert_eq!(final_reads, Some(reads));
        assert_eq!(
            telemetry
                .lock()
                .dpi
                .conflicts(verified.sequence, Value::Active(verified.reading)),
            repeat || stage == 0
        );
        assert_eq!(verified.error, None);
        drop(device);
        assert_eq!(writes.len(), 2);
    }
}

#[test]
fn switch_and_return_while_queued_or_reading_never_writes() {
    for queued in [true, false] {
        let mut writes = vec![];
        let mut device = mock(&mut writes, false);
        let initial = device.config().unwrap();
        let telemetry = connected();
        let original = initial.reading();
        telemetry.report(original);
        let mut base = initial.settings().base;
        base.changed_seq = telemetry.lock().dpi.changed_seq;
        let command = DeviceCommand::Dpi(Action::Set { base, value: 810 });
        let change = || {
            telemetry.report(Reading {
                stage: 0,
                ..original
            });
            telemetry.report(original);
        };
        if queued {
            change();
            assert_eq!(command.check(&telemetry.lock()), Err(Error::Conflict));
        } else {
            assert!(command.check(&telemetry.lock()).is_ok());
        }
        let lease = Arc::new(());
        let (request, _rx) = Request::new(command);
        let guard = Guard {
            lease: Arc::downgrade(&lease),
            deadline: request.deadline,
            started: &request.started,
            caller: &request.reply,
        };
        let DeviceCommand::Dpi(action) = request.command else {
            panic!("expected DPI")
        };
        let mut inject = !queued;
        let mut channel = Channel(|packet: &[u8]| {
            if inject {
                change();
                inject = false;
            }
            (device.0)(packet)
        });
        assert_eq!(
            channel.execute(action, &guard, &telemetry).unwrap_err(),
            Error::Conflict
        );
        drop(device);
        assert!(writes.is_empty());
    }
}

#[test]
fn verified_x_survives_only_until_y_is_dispatched() {
    for sent_y in [false, true] {
        let mut writes = vec![];
        let mut device = mock(&mut writes, false);
        let base = device.config().unwrap().settings().base;
        let mut lease = Some(Arc::new(()));
        let (r, _rx) = Request::new(DeviceCommand::Dpi(Action::Inspect));
        let guard = Guard {
            lease: Arc::downgrade(lease.as_ref().unwrap()),
            deadline: r.deadline,
            started: &r.started,
            caller: &r.reply,
        };
        let mut after_x = 0;
        let mut channel = Channel(|p: &[u8]| {
            let result = (device.0)(p);
            let address = u16::from_le_bytes([p[4], p[5]]);
            if after_x > 0 && ((!sent_y && after_x == 6) || (sent_y && address == 0xcca)) {
                lease.take();
            }
            if after_x > 0 || p[2] == WRITE {
                after_x += 1;
            }
            result
        });
        let outcome = channel
            .execute(Action::Set { base, value: 810 }, &guard, &connected())
            .map(observed)
            .unwrap_or_else(Outcome::from);
        assert_eq!(outcome.reply.unwrap_err(), Error::Unconfirmed);
        drop(device);
        assert_eq!(writes.len(), if sent_y { 2 } else { 1 });
        if sent_y {
            assert!(outcome.observation.is_none());
        } else {
            assert_eq!(
                outcome.observation.unwrap().dpi,
                Patch::Set(Value::Active(Reading {
                    profile: 1,
                    stage: 1,
                    axes: [810, 800]
                }))
            );
        }
    }
}

#[test]
fn revoked_edits_never_revive_after_recovery() {
    use crate::features::{dpi::EDITABLE, Grants, Operation};
    for interrupt in [0, 1, 2, 3] {
        let grants = Arc::new(Grants::default());
        let telemetry = Telemetry::new(&grants);
        telemetry.lock().set_available(EDITABLE);
        let inspect = grants.lease(
            Operation::InspectStages,
            crate::features::AuthorizationOrder::next(),
        );
        let mut writes = vec![];
        let mut device = mock(&mut writes, false);
        let base = device.config().unwrap().settings().base;
        let (r, _rx) = Request::new(DeviceCommand::Dpi(Action::Inspect));
        let mut guard = Guard {
            lease: grants.lease(Operation::SetDpi, r.submitted),
            deadline: r.deadline,
            started: &r.started,
            caller: &r.reply,
        };
        let revoke = || {
            let mut state = telemetry.lock();
            for operations in [&[Operation::InspectStages][..], EDITABLE] {
                crate::core::state::DeviceUpdate {
                    available: Some(operations),
                    ..Default::default()
                }
                .accept(&mut state, 1);
            }
        };
        if interrupt == 0 || interrupt == 3 {
            revoke();
        }
        if interrupt == 3 {
            // Coordinator dispatch after recovery, with the original request.
            guard.lease = grants.lease(Operation::SetDpi, r.submitted);
        }
        let mut channel = Channel(|packet: &[u8]| {
            if (interrupt == 1 && packet[4..6] == 0xc98u16.to_le_bytes())
                || (interrupt == 2 && packet[2] == WRITE)
            {
                revoke()
            }
            (device.0)(packet)
        });
        let result = channel.execute(Action::Set { base, value: 810 }, &guard, &telemetry);
        assert_eq!(
            result.unwrap_err(),
            if interrupt == 2 {
                Error::Unconfirmed
            } else {
                Error::Unavailable
            }
        );
        drop(device);
        assert_eq!(writes.len(), usize::from(interrupt == 2));
        assert_eq!(guard.lease.strong_count(), 0);
        assert_eq!(inspect.strong_count(), 1);
        assert_eq!(
            grants.lease(Operation::SetDpi, r.submitted).strong_count(),
            0
        );
        assert_eq!(
            grants
                .lease(
                    Operation::SetDpi,
                    crate::features::AuthorizationOrder::next()
                )
                .strong_count(),
            1
        );
    }
}
