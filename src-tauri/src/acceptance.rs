//! ADR 001. Synthetic routes never open hardware. Report fixtures are from the original parser tests.
use crate::{
    adapters::{g87_v2, vt3s_pro_v2::ADAPTER as MOUSE},
    alerts::Alerts,
    core::{
        identity::{EndpointId, Route},
        state::{
            Change, Changes, Connection, DeviceUpdate,
            Patch::{Clear, Set},
            Sample, Samples,
        },
        Capability, Profile, Registry,
    },
    settings::Preferences,
};
use std::collections::HashMap;

fn route(path: &[u8]) -> Route {
    Route {
        endpoint: EndpointId::from_path(path),
        address: None,
    }
}
fn level(n: u8) -> DeviceUpdate {
    DeviceUpdate {
        level: Set(n),
        ..Default::default()
    }
}
fn battery(n: u8, c: bool) -> DeviceUpdate {
    DeviceUpdate {
        charging: Set(c),
        ..level(n)
    }
}
fn dpi(n: u16) -> DeviceUpdate {
    DeviceUpdate {
        dpi: Set(crate::features::dpi::Value::Scalar(n)),
        ..Default::default()
    }
}
fn keyboard() -> Profile {
    g87_v2::profile(0x3033).unwrap().profile()
}

#[test]
fn t01_independent_timestamps() {
    let mut s = Samples::default();
    assert_eq!(s.apply(level(42), 1).level, Change::First);
    s.apply(dpi(800), 2);
    s.apply(
        DeviceUpdate {
            polling_rate: Set(4000),
            ..Default::default()
        },
        3,
    );
    assert_eq!(s.level, Some(Sample { value: 42, time: 1 }));
    assert_eq!(
        s.dpi,
        Some(Sample {
            value: 800,
            time: 2
        })
    );
    assert_eq!(
        s.polling_rate,
        Some(Sample {
            value: 4000,
            time: 3
        })
    );
}
#[test]
fn t02_omission_preserves_charging() {
    let mut s = Samples::default();
    s.apply(battery(42, true), 1);
    s.apply(level(41), 2);
    assert_eq!(
        s.charging,
        Some(Sample {
            value: true,
            time: 1
        })
    );
}
#[test]
fn t03_explicit_invalidation() {
    let mut s = Samples::default();
    s.apply(
        DeviceUpdate {
            dpi: Set(crate::features::dpi::Value::Scalar(800)),
            ..battery(42, true)
        },
        1,
    );
    let before = s;
    let changes = s.apply(
        DeviceUpdate {
            charging: Clear,
            ..Default::default()
        },
        2,
    );
    assert_eq!(
        changes,
        Changes {
            charging: Change::Invalidated,
            ..Default::default()
        }
    );
    assert_eq!(
        s,
        Samples {
            charging: None,
            ..before
        }
    );
}
#[test]
fn t04_heartbeat_is_not_a_change() {
    let mut r = Registry::default();
    let b = r.bind(route(b"a"), keyboard(), None);
    r.commit(b, level(80), 1).unwrap();
    let repeat = r.commit(b, level(80), 2).unwrap();
    assert!(!repeat.changed());
    assert_eq!(repeat.changes, Changes::default());
    assert_eq!(r.snapshot()[0].samples.level.unwrap().time, 2);
    assert!(!r.commit(b, level(80), 31).unwrap().changed());
}
#[test]
fn t05_atomic_alerts() {
    let mut r = Registry::default();
    let b = r.bind(route(b"a"), keyboard(), None);
    let mut alerts = Alerts::default();
    let prefs = Preferences {
        threshold: 20,
        enabled: true,
    };
    let mut submit = |u, t| {
        r.commit(b, u, t).unwrap();
        delivered(&mut alerts, &r, prefs, t)
    };
    assert_eq!(submit(battery(21, false), 1), None);
    assert_eq!(submit(battery(19, true), 2), None);
    assert_eq!(
        submit(
            DeviceUpdate {
                charging: Clear,
                ..level(17)
            },
            3
        ),
        None
    );
    assert_eq!(submit(battery(17, false), 4), Some(17));
    assert_eq!(submit(battery(15, false), 5), None);
    assert_eq!(submit(battery(22, false), 6), None);
    assert_eq!(submit(battery(0, false), 7), Some(0));
}
#[test]
fn t06_late_data_error_and_disconnect() {
    let mut r = Registry::default();
    let old = r.bind(route(b"one"), keyboard(), None);
    let new = r.bind(route(b"one"), keyboard(), None);
    r.commit(new, level(60), 1).unwrap();
    assert!(r.commit(old, level(20), 2).is_none());
    assert!(!r.status(old, Connection::Timeout));
    assert!(!r.remove(old));
    let d = &r.snapshot()[0];
    assert_eq!(d.connection, Connection::Reporting);
    assert_eq!(d.samples.level.unwrap().value, 60);
    assert!(r.status(new, Connection::Timeout));
    assert_eq!(r.snapshot()[0].samples, d.samples);
}
#[test]
fn t07_distinct_devices_without_evidence() {
    let mut r = Registry::default();
    r.bind(route(b"a"), keyboard(), None);
    r.bind(route(b"b"), keyboard(), None);
    let devices = r.snapshot();
    let mut prefs = HashMap::new();
    prefs.insert(devices[0].id.clone(), 15);
    prefs.insert(devices[1].id.clone(), 20);
    assert_eq!(prefs.len(), 2);
}
#[test]
fn t08_verified_switch_keeps_preference_key_and_reselects_profile() {
    let mut r = Registry::default();
    let key = Some("test:peripheral-1");
    let old = r.bind(route(b"wireless"), MOUSE.profile(), key);
    r.commit(old, level(60), 1).unwrap();
    let prefs = HashMap::from([(r.snapshot()[0].id.clone(), ("桌面鼠标", 20))]);
    let wired = Profile {
        capabilities: &[Capability::Battery {
            read: true,
            charging: crate::core::ChargingSupport::Supported,
        }],
        ..MOUSE.profile()
    };
    let new = r.bind(route(b"wired"), wired, key);
    assert_eq!(r.snapshot().len(), 1);
    assert_eq!(r.snapshot()[0].profile.capabilities.len(), 2);
    r.commit(new, level(61), 2).unwrap();
    assert!(r.remove(old));
    let d = &r.snapshot()[0];
    assert_eq!(prefs[&d.id], ("桌面鼠标", 20));
    assert_eq!(d.profile.capabilities, wired.capabilities);
}
#[test]
fn t09_rebind_only_one_slot() {
    let mut r = Registry::default();
    let first = Route {
        address: Some(1),
        ..route(b"shared")
    };
    let second = Route {
        address: Some(2),
        ..first
    };
    let a = r.bind(first, MOUSE.profile(), None);
    let b = r.bind(second, keyboard(), None);
    r.commit(a, dpi(800), 1).unwrap();
    r.commit(b, level(42), 2).unwrap();
    let old_id = r.snapshot()[0].id.clone();
    let c = r.bind(first, MOUSE.profile(), None);
    assert!(r.commit(a, dpi(400), 3).is_none());
    assert!(!r.remove(a));
    r.commit(b, level(41), 4).unwrap();
    r.commit(c, dpi(1600), 5).unwrap();
    let d = r.snapshot();
    assert_ne!(d[0].id, old_id);
    assert_eq!(d[0].samples.dpi.unwrap().value, 1600);
    assert_eq!(d[1].samples.level.unwrap().value, 41);
    assert!(d[1].samples.dpi.is_none());
}
#[test]
fn t10_capability_before_first_sample() {
    let mut r = Registry::default();
    r.bind(route(b"a"), MOUSE.profile(), None);
    let d = &r.snapshot()[0];
    assert!(d.profile.capabilities.contains(&Capability::Dpi {
        current: true,
        operations: &[]
    }));
    assert_eq!(d.connection, Connection::Waiting);
    assert!(d.samples.dpi.is_none());
}
#[test]
fn t11_dpi_never_refreshes_battery() {
    let mut r = Registry::default();
    let b = r.bind(route(b"a"), MOUSE.profile(), None);
    r.commit(b, level(42), 1).unwrap();
    for time in 2..=120 {
        r.commit(b, dpi(800), time).unwrap();
    }
    let s = r.snapshot()[0].samples;
    assert_eq!(s.level.unwrap().time, 1);
    assert_eq!(s.dpi.unwrap().time, 120);
}
#[test]
fn t12_protocol_replay() {
    let mut r = Registry::default();
    let mouse = r.bind(route(b"a"), MOUSE.profile(), None);
    let Some(parse) = MOUSE.acquisition.stream else {
        panic!()
    };
    let report = [
        7, 64, 1, 32, 3, 32, 3, 1, 48, 0, 6, 130, 0, 166, 70, 16, 0, 5, 192,
    ];
    r.commit(mouse, parse(&report).unwrap(), 1).unwrap();
    let d = &r.snapshot()[0];
    assert_eq!(d.link, "2.4 GHz");
    assert_eq!(d.samples.level.unwrap().value, 48);
    assert_eq!(d.samples.dpi.unwrap().value, 800);
    assert!(!d.samples.charging.unwrap().value);
    assert_eq!(
        delivered(&mut Alerts::default(), &r, Preferences::default(), 1),
        None
    );
    for (pid, interval, link) in [(0x2015, 30, "USB"), (0x3033, 180, "2.4 GHz")] {
        let adapter = g87_v2::profile(pid).unwrap();
        let q = adapter.acquisition.query.unwrap();
        let parse = |reply: &[u8]| {
            (q.run)(&mut |p, accept| {
                let b = if p[2] == 4 {
                    crate::protocols::glw::base_reply().to_vec()
                } else {
                    assert_eq!(&p[..6], &[0, 85, 5, 0, 56, 56]);
                    reply.to_vec()
                };
                accept(&b).then_some(b)
            })
        };
        assert_eq!(adapter.acquisition.policy.interval, Some(interval));

        let mut reply = [0; 64];
        reply[..5].copy_from_slice(&[170, 5, 0, 28, 56]);
        reply[40] = 228;
        let b = r.bind(route(b"b"), adapter.profile(), None);
        r.commit(b, parse(&reply).unwrap(), 2).unwrap();
        let wire = serde_json::to_value(&r.snapshot()[1]).unwrap();
        assert_eq!(wire["link"], link);
        assert_eq!(wire["pollSeconds"], interval);
        assert_eq!(wire["freshnessSeconds"], interval + 30);
        assert_eq!(wire["samples"]["level"]["value"], 100);
        assert_eq!(wire["samples"]["charging"]["value"], true);
        assert_eq!(wire["capabilities"][0]["kind"], "battery");
        assert!(wire["samples"]["dpi"].is_null());
    }
    assert_eq!(
        serde_json::to_string(&Preferences::default()).unwrap(),
        r#"{"enabled":true,"threshold":15}"#
    );
}

#[test]
fn disabled_and_unknown_are_not_low_battery_events() {
    let mut r = Registry::default();
    let b = r.bind(route(b"test"), keyboard(), None);
    let mut alerts = Alerts::default();
    for (t, update, enabled, expected) in [
        (1, level(10), true, None),
        (2, battery(9, false), false, None),
        (3, battery(8, false), true, Some(8)),
        (4, battery(7, false), true, None),
    ] {
        r.commit(b, update, t).unwrap();
        assert_eq!(
            delivered(
                &mut alerts,
                &r,
                Preferences {
                    enabled,
                    threshold: 15
                },
                t
            ),
            expected
        );
    }
}

fn delivered(alerts: &mut Alerts, r: &Registry, prefs: Preferences, time: u64) -> Option<u8> {
    let mut sent = None;
    alerts.evaluate(
        &r.snapshot(),
        prefs,
        time,
        std::time::Instant::now(),
        |_, level| {
            sent = Some(level);
            true
        },
    );
    sent
}

#[test]
fn same_charging_value_restores_eligibility() {
    let mut r = Registry::default();
    let b = r.bind(route(b"a"), MOUSE.profile(), None);
    let mut alerts = Alerts::default();
    let mut submit = |u, t| {
        r.commit(b, u, t).unwrap();
        delivered(&mut alerts, &r, Preferences::default(), t)
    };
    assert_eq!(submit(battery(21, false), 1), None);
    assert_eq!(submit(level(15), 100), None);
    assert_eq!(
        submit(
            DeviceUpdate {
                charging: Set(false),
                ..Default::default()
            },
            101
        ),
        Some(15)
    );
    assert_eq!(submit(level(15), 102), None);
}

#[test]
fn only_explicitly_unsupported_charging_allows_missing_data() {
    use crate::core::ChargingSupport::*;
    for (capabilities, expected) in [
        (
            &[Capability::Battery {
                read: true,
                charging: Unknown,
            }],
            None,
        ),
        (
            &[Capability::Battery {
                read: true,
                charging: Supported,
            }],
            None,
        ),
        (
            &[Capability::Battery {
                read: true,
                charging: Unsupported,
            }],
            Some(10),
        ),
    ] {
        let mut r = Registry::default();
        let b = r.bind(
            route(b"a"),
            Profile {
                capabilities,
                ..keyboard()
            },
            None,
        );
        r.commit(b, level(10), 1).unwrap();
        assert_eq!(
            delivered(&mut Alerts::default(), &r, Preferences::default(), 1),
            expected
        );
    }
}

#[test]
fn frequent_reports_respect_retry_deadlines_and_budget() {
    use std::time::{Duration, Instant};
    let start = Instant::now();
    for succeed in [true, false] {
        let mut r = Registry::default();
        let b = r.bind(route(b"b"), keyboard(), None);
        let mut alerts = Alerts::default();
        let mut calls = Vec::new();
        for t in 0..500 {
            r.commit(b, battery(10, false), t).unwrap();
            let next = alerts.evaluate(
                &r.snapshot(),
                Preferences::default(),
                t,
                start + Duration::from_secs(t),
                |_, _| {
                    calls.push(t);
                    succeed && t >= 30
                },
            );
            if t < 30 {
                assert_eq!(next, Some(start + Duration::from_secs(30)))
            }
        }
        assert_eq!(
            calls,
            if succeed {
                vec![0, 30]
            } else {
                vec![0, 30, 90, 210]
            }
        );
    }
}

#[test]
fn retry_rechecks_current_snapshot_without_new_reports() {
    use std::time::{Duration, Instant};
    for case in [
        "charging",
        "stale",
        "disabled",
        "removed",
        "recovered",
        "unchanged",
    ] {
        let mut r = Registry::default();
        let b = r.bind(route(b"a"), MOUSE.profile(), None);
        r.commit(b, battery(12, false), 1).unwrap();
        let mut alerts = Alerts::default();
        let mut prefs = Preferences::default();
        let now = Instant::now();
        let next = alerts
            .evaluate(&r.snapshot(), prefs, 1, now, |_, _| false)
            .unwrap();
        let id = r.snapshot()[0].id.clone();
        assert!(alerts.failed(&id));
        assert_eq!(next, now + Duration::from_secs(30));
        match case {
            "charging" => {
                r.commit(b, battery(12, true), 30);
            }
            "disabled" => prefs.enabled = false,
            "removed" => {
                r.remove(b);
            }
            "recovered" => {
                r.commit(b, battery(90, false), 30);
            }
            _ => {}
        }
        let mut called = false;
        let time = if case == "stale" { 100 } else { 31 };
        assert_eq!(
            alerts.evaluate(&r.snapshot(), prefs, time, next, |_, _| {
                called = true;
                true
            }),
            None
        );
        assert_eq!(called, case == "unchanged");
        if matches!(case, "removed" | "recovered" | "unchanged") {
            assert!(!alerts.failed(&id));
        }
    }
}

#[test]
fn last_equal_observation_has_a_fixed_flush_deadline() {
    use std::time::{Duration, Instant};
    let mut publisher = crate::Publisher::default();
    let mut r = Registry::default();
    let b = r.bind(route(b"mouse"), MOUSE.profile(), None);
    let start = Instant::now();
    let mut submit = |t| {
        let event = r.commit(b, battery(44, false), 1000 + t).unwrap();
        publisher.schedule(start + Duration::from_secs(t), event.requires_snapshot())
    };
    assert_eq!(submit(0), None);
    let flush = start + Duration::from_secs(30);
    assert_eq!(submit(1), Some(flush));
    assert_eq!(submit(29), Some(flush));
    assert_eq!(publisher.schedule(flush, false), None);
    assert_eq!(r.snapshot()[0].samples.level.unwrap().time, 1029);
}

#[test]
fn stale_mouse_recovers_immediately_after_keyboard_push() {
    use std::time::{Duration, Instant};
    let mut publisher = crate::Publisher::default();
    let mut r = Registry::default();
    let mouse = r.bind(route(b"mouse"), MOUSE.profile(), None);
    let keyboard = r.bind(route(b"keyboard"), keyboard(), None);
    let start = Instant::now();
    let mut submit = |binding, value, t| {
        let event = r.commit(binding, level(value), 1029 + t).unwrap();
        publisher.schedule(start + Duration::from_secs(t), event.requires_snapshot())
    };
    assert_eq!(submit(mouse, 44, 0), None);
    assert_eq!(submit(keyboard, 81, 1), None);
    assert_eq!(submit(keyboard, 80, 100), None);
    assert_eq!(submit(mouse, 44, 101), None);
    assert_eq!(
        submit(mouse, 44, 102),
        Some(start + Duration::from_secs(131))
    );
}

#[test]
fn freshness_is_independent_of_value_changes_and_omitted_fields() {
    let mut r = Registry::default();
    let mouse = r.bind(route(b"mouse"), MOUSE.profile(), None);
    let ttl = MOUSE.profile().freshness_seconds;
    r.commit(mouse, battery(44, false), 1);
    assert!(!r
        .commit(mouse, level(44), 1 + ttl)
        .unwrap()
        .requires_snapshot());
    assert!(!r
        .commit(mouse, level(44), 2 + ttl)
        .unwrap()
        .requires_snapshot());
    let restored = r.commit(mouse, battery(44, false), 3 + ttl).unwrap();
    assert!(!restored.changed());
    assert!(restored.requires_snapshot());
}

#[test]
fn threshold_change_reuses_samples_and_rearms_at_full_charge() {
    let mut r = Registry::default();
    let b = r.bind(route(b"keyboard"), keyboard(), None);
    let mut a = Alerts::default();
    r.commit(b, battery(18, false), 1);
    assert_eq!(delivered(&mut a, &r, Preferences::default(), 1), None);
    let mut p = Preferences {
        enabled: true,
        threshold: 20,
    };
    assert_eq!(delivered(&mut a, &r, p, 2), Some(18));
    p.threshold = 99;
    r.commit(b, battery(100, true), 3);
    assert_eq!(delivered(&mut a, &r, p, 3), None);
    r.commit(b, battery(99, false), 4);
    assert_eq!(delivered(&mut a, &r, p, 4), Some(99));
}

#[test]
fn dpi_commands_require_the_current_writable_binding() {
    let mut r = Registry::default();
    let adapter = crate::adapters::vt3s_pro_v2::WIRELESS;
    let profile = adapter.profile();
    let command = crate::command::DeviceCommand::Dpi(crate::features::dpi::Action::Inspect);
    let Some(parse) = adapter.acquisition.stream else {
        panic!()
    };
    let mut report = [0; 19];
    report[..9].copy_from_slice(&[7, 64, 1, 32, 3, 32, 3, 1, 48]);
    let path = route(b"receiver");
    let first = r.bind(path, profile, None);
    let id = r.snapshot()[0].id.clone();
    assert_eq!(
        r.command_target(&id, first.generation, command.operation()),
        None
    );
    r.commit(first, parse(&report).unwrap(), 1);
    assert_eq!(
        r.command_target(&id, first.generation, command.operation()),
        Some(first)
    );
    assert_eq!(
        serde_json::to_value(&r.snapshot()[0]).unwrap()["available"][0],
        "inspectStages"
    );
    for link in [1, 2, 15] {
        report[1] = link;
        r.commit(first, parse(&report).unwrap(), 2);
        assert!(!r.accepts_result(first));
        assert_eq!(
            r.command_target(&id, first.generation, command.operation()),
            None
        );
    }
    report[1] = 0;
    let next = r.bind(path, profile, None);
    r.commit(next, parse(&report).unwrap(), 2);
    assert_eq!(
        r.command_target(&id, first.generation, command.operation()),
        None
    );
    let cable = r.bind(path, MOUSE.profile(), None);
    r.commit(cable, parse(&report).unwrap(), 3);
    assert_eq!(
        r.command_target(&id, cable.generation, command.operation()),
        None
    );
}

#[test]
#[ignore = "requires one connected VT3S Pro V2 receiver, reads settings only"]
fn receiver_dpi_readback() {
    use crate::{
        command::{DeviceCommand, Request, Response},
        features::dpi,
        monitor::Event,
        session::Session,
    };
    use std::{
        sync::{mpsc, Arc},
        time::Duration,
    };
    let api = Arc::new(hidapi::HidApi::new().unwrap());
    let mut matches = api.device_list().filter(|d| {
        crate::adapters::identify(d).is_some_and(|a| a.execute.is_some() && a.model == MOUSE.model)
    });
    let info = matches.next().unwrap().clone();
    assert!(matches.next().is_none());
    let adapter = crate::adapters::identify(&info).unwrap();
    let binding = Registry::default().bind(route(info.path().to_bytes()), adapter.profile(), None);
    let (tx, rx) = mpsc::sync_channel(16);
    let s = Session::start(api.clone(), info, adapter, binding, tx, None);
    let until = std::time::Instant::now() + Duration::from_secs(35);
    loop {
        let event = rx
            .recv_timeout(until.saturating_duration_since(std::time::Instant::now()))
            .unwrap();
        if let Event::Sample(_, u, _) = event {
            if u.available
                .unwrap_or_default()
                .contains(&crate::features::Operation::InspectStages)
            {
                break;
            }
        }
        assert!(
            std::time::Instant::now() < until,
            "no eligible radio report"
        );
    }
    let (request, _rx) = Request::new(DeviceCommand::Dpi(dpi::Action::Inspect));
    s.dispatch(request);
    loop {
        if let Event::Completed(source, _, outcome, _, _) =
            rx.recv_timeout(Duration::from_secs(10)).unwrap()
        {
            assert_eq!(source, binding);
            let Response::Dpi(config) = outcome.reply.unwrap() else {
                panic!("expected DPI")
            };
            println!("DPI settings: {config:?}");
            assert!(usize::from(config.active) < config.stages.len());
            break;
        }
    }
    s.join();
}

#[test]
fn context_only_change_publishes_even_in_the_same_second() {
    let mut r = Registry::default();
    let mouse = r.bind(route(b"mouse"), MOUSE.profile(), None);
    let mut latest = crate::features::Evidence::default();
    let reading = crate::features::dpi::Reading {
        profile: 0,
        stage: 1,
        axes: [800, 800],
    };
    let mut observe = |reading| {
        let mut u = DeviceUpdate {
            dpi: Set(crate::features::dpi::Value::Active(reading)),
            ..Default::default()
        };
        u.accept(&mut latest, 100);
        u
    };
    r.commit(mouse, observe(reading), 100).unwrap();
    assert!(r.commit(mouse, observe(reading), 100).is_none());
    for next in [
        crate::features::dpi::Reading {
            stage: 0,
            ..reading
        },
        crate::features::dpi::Reading {
            stage: 0,
            axes: [800, 400],
            ..reading
        },
        crate::features::dpi::Reading {
            stage: 0,
            axes: [800, 400],
            profile: 1,
        },
    ] {
        let commit = r.commit(mouse, observe(next), 100).unwrap();
        assert!(!commit.changed());
        assert!(commit.requires_snapshot());
    }
    let d = &r.snapshot()[0];
    assert_eq!(d.edits.dpi, Some(5));
    assert_eq!(d.samples.dpi.unwrap().value, 800);
}

use crate::{command::Outcome, features::dpi::Value, features::Evidence};
fn record(state: &mut Evidence, r: crate::features::dpi::Reading) -> u64 {
    let mut u = DeviceUpdate {
        dpi: Set(Value::Active(r)),
        ..Default::default()
    };
    u.accept(state, 100);
    state.dpi.changed_seq
}
#[test]
fn stream_and_command_observations_are_ordered_by_dpi_context() {
    use crate::{command::CommandError::*, features::dpi::Reading};
    let original = Reading {
        profile: 0,
        stage: 1,
        axes: [800, 800],
    };
    let mut latest = Evidence::default();
    record(&mut latest, original);
    let sequence = latest.clock.position();
    let completion = |reading| Outcome {
        sequence,
        sampled_at: 100,
        observation: Some(DeviceUpdate {
            dpi: Set(Value::Active(reading)),
            ..Default::default()
        }),
        reply: Err(Invalid),
    };
    let revision = latest.dpi.changed_seq;
    assert_eq!(record(&mut latest, original), revision);
    assert_eq!(latest.clock.position(), sequence + 1);
    for new in [
        Reading {
            stage: 0,
            axes: [400; 2],
            ..original
        },
        Reading {
            stage: 2,
            ..original
        },
        Reading {
            profile: 1,
            ..original
        },
    ] {
        record(&mut latest, new);
        let stale = completion(original).reconcile(&mut latest, false);
        assert_eq!(stale.reply.unwrap_err(), Conflict);
        assert!(stale.observation.is_none());
        assert_eq!(latest.dpi.value, Some(Value::Active(new)));
        assert_eq!(
            completion(original)
                .reconcile(&mut latest, true)
                .reply
                .unwrap_err(),
            Unconfirmed
        );
        assert!(completion(new)
            .reconcile(&mut latest, true)
            .observation
            .is_some());
    }
}

#[test]
fn returning_to_original_stage_without_an_intermediate_report_rejects_stale_success() {
    use crate::features::dpi::Reading;
    let original = Reading {
        profile: 0,
        stage: 1,
        axes: [800; 2],
    };
    let target = Reading {
        stage: 0,
        axes: [400; 2],
        ..original
    };
    let mut latest = Evidence::default();
    record(&mut latest, original);
    let sequence = latest.clock.position();
    record(&mut latest, original);
    let outcome = Outcome {
        sequence,
        sampled_at: 101,
        observation: Some(DeviceUpdate {
            dpi: Set(Value::Active(target)),
            ..Default::default()
        }),
        reply: Ok(crate::command::Response::Dpi(
            crate::features::dpi::Settings {
                base: crate::features::dpi::EditBase {
                    changed_seq: 0,
                    config_token: String::new(),
                },
                active: 0,
                stages: vec![400, 800],
                split: false,
                max: 60000,
            },
        )),
    };
    let result = outcome.reconcile(&mut latest, true);
    assert_eq!(
        result.reply.unwrap_err(),
        crate::command::CommandError::Unconfirmed
    );
    assert!(result.observation.is_none());
    assert_eq!(latest.dpi.value, Some(Value::Active(original)));
}

#[test]
fn scalar_and_inspect_only_permissions_are_independent() {
    use crate::features::{Evidence, Operation::*};
    let mut registry = Registry::default();
    let binding = registry.bind(
        route(b"scalar"),
        Profile {
            capabilities: &[Capability::Dpi {
                current: true,
                operations: &[InspectStages],
            }],
            ..MOUSE.profile()
        },
        None,
    );
    let mut state = Evidence::default();
    let mut update = dpi(800);
    update.available = Some(crate::features::dpi::EDITABLE);
    update.accept(&mut state, 10);
    registry.commit(binding, update, 10);
    let d = &registry.snapshot()[0];
    assert_eq!(d.samples.dpi.unwrap().value, 800);
    assert_eq!(serde_json::to_value(d).unwrap()["edits"]["dpi"], 1);
    assert_eq!(
        registry.command_target(&d.id, binding.generation, InspectStages),
        Some(binding)
    );
    for op in [SelectStage, SetDpi] {
        assert_eq!(registry.command_target(&d.id, binding.generation, op), None);
    }
    let mut other = Evidence::default();
    dpi(400).accept(&mut other, 11);
    dpi(800).accept(&mut state, 12);
    assert_eq!(
        (
            state.dpi.seen_seq,
            state.dpi.changed_seq,
            other.dpi.seen_seq
        ),
        (2, 1, 1)
    );
    assert_eq!(other.dpi.value, Some(400.into()));
}

#[test]
fn another_model_reuses_query_protocol_with_interleaved_reports() {
    let keyboard = g87_v2::profile(0x3033).unwrap();
    let model = crate::adapters::Adapter {
        model: "another",
        name: "Another",
        ..keyboard
    };
    let mut plan = model.acquisition;
    plan.stream = Some(|packet| {
        (matches!(packet.len(), 56 | 96 | 128) && packet.iter().all(|&b| b == 1)).then(|| level(35))
    });
    for length in [56, 96, 128] {
        let mut config = vec![0; 64];
        config[..5].copy_from_slice(&[170, 5, 0, 28, 56]);
        config[40] = 228;
        let mut packets = [
            crate::protocols::glw::base_reply().to_vec(),
            vec![1; length],
            vec![0],
            config,
            vec![1; length],
        ]
        .into_iter();
        let mut read = |buf: &mut [u8], _: i32| {
            let p = packets.next()?;
            let n = buf.len().min(p.len());
            buf[..n].copy_from_slice(&p[..n]);
            Some(n)
        };
        let mut requests = vec![];
        let mut levels = vec![];
        let reply = plan
            .exchange(
                |bytes| {
                    requests.push(bytes[2]);
                    Some(bytes.len())
                },
                &mut read,
                |u| {
                    levels.push(u.level);
                    true
                },
            )
            .unwrap();
        levels.push(reply.level);
        let mut buf = [0; crate::acquisition::STREAM_BUFFER_SIZE];
        let n = read(&mut buf, 5000).unwrap();
        levels.push(plan.stream.unwrap()(&buf[..n]).unwrap().level);
        assert_eq!(requests, [4, 5]);
        assert_eq!(levels, [Set(35), Set(100), Set(35)]);
    }
    assert_eq!(model.profile().poll_seconds, Some(180));
    assert_eq!(
        model.profile().capabilities,
        keyboard.profile().capabilities
    );
}

#[test]
fn atk_receiver_identifies_the_paired_mouse_and_alerts_only_on_battery() {
    use crate::adapters::atk_f1_v2::identify;
    for (pid, mid, name) in [
        (0x11d9, 7, "ATK F1 V2 Extreme"),
        (0x11d9, 8, "ATK F1 V2 Ultimate"),
        (0x11d9, 12, "ATK F1 V2 Ultra Max"),
        (0x11d9, 13, "ATK F1 V2 Leviatán"),
        (0x1278, 33, "ATK F1 V2 Ultra Max"),
        (0x11d9, 10, "ATK 8K Mouse"),
    ] {
        let adapter = identify(0x373b, pid, 0xff02, 2).unwrap();
        assert!(adapter.execute.is_none());
        let mut registry = Registry::default();
        let binding = registry.bind(route(b"atk"), adapter.profile(), None);
        let mut alerts = Alerts::default();
        let prefs = Preferences {
            threshold: 15,
            enabled: true,
        };
        for (time, charging, alert) in [(1, 1, None), (2, 0, Some(13)), (3, 0, None)] {
            let mut replies = [(3, 1, 1, 0), (16, 2, 1, mid), (4, 2, 13, charging)].into_iter();
            let mut sent = vec![];
            let update = adapter
                .acquisition
                .exchange(
                    |p| {
                        assert_eq!(p.len(), 17);
                        assert_eq!(p[0], 8);
                        assert!(p[2..16].iter().all(|&b| b == 0));
                        assert_eq!(p[16], 0x4d - p[1]);
                        sent.push(p[1]);
                        Some(p.len())
                    },
                    |buf, _| {
                        let (cmd, len, v, w) = replies.next()?;
                        buf[..8].copy_from_slice(&[8, cmd, 0, 0, 0, len, v, w]);
                        buf[16] = 0x55u8.wrapping_sub(cmd + 8 + len + v + w);
                        Some(17)
                    },
                    |_| panic!(),
                )
                .unwrap();
            assert_eq!(sent, [3, 16, 4]);
            registry.commit(binding, update, time).unwrap();
            let device = &registry.snapshot()[0];
            assert_eq!(device.profile.name, name);
            assert_eq!(device.link, "2.4 GHz");
            assert_eq!(delivered(&mut alerts, &registry, prefs, time), alert);
        }
    }
}
