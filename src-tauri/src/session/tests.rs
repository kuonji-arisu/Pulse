use super::*;
#[test]
fn t12_profile_and_config_ignore_unrelated_reply() {
    let plan = crate::adapters::g87_v2::profile(0x3033)
        .unwrap()
        .acquisition;
    let (mut writes, mut reads) = (0, 0);
    let update = plan
        .exchange(
            |packet| {
                writes += 1;
                Some(packet.len())
            },
            |buf, _| {
                reads += 1;
                if reads == 2 {
                    buf[..64].copy_from_slice(&crate::protocols::glw::base_reply());
                }
                if reads == 3 {
                    buf[..5].copy_from_slice(&[170, 5, 0, 28, 56]);
                    buf[40] = 228;
                }
                Some(64)
            },
            |_| true,
        )
        .unwrap();
    assert_eq!((writes, reads), (2, 3));
    assert_eq!(update.level, crate::core::state::Patch::Set(100));
}

#[test]
fn poll_backoff_is_bounded_and_resets_on_success() {
    let mut retry = PollBackoff::default();
    assert_eq!(
        [(); 6].map(|_| retry.delay(180, false)),
        [10, 30, 60, 120, 180, 180]
    );
    assert_eq!(retry.delay(180, true), 180);
    assert_eq!([(); 4].map(|_| retry.delay(30, false)), [10, 30, 30, 30]);
}

#[test]
fn simulated_light_uses_the_same_queue_and_lease() {
    use crate::{
        adapters::g87_v2,
        command::{DeviceCommand, Outcome, Response},
        core::identity::{EndpointId, Route},
        protocols::glw,
    };
    let mut registry = crate::core::Registry::default();
    let keyboard = g87_v2::profile(0x3033).unwrap();
    let binding = registry.bind(
        Route {
            endpoint: EndpointId::from_path(b"mock"),
            address: Some(1),
        },
        keyboard.profile(),
        None,
    );
    let grants = Arc::new(Grants::default());
    let observations = Observations::new(&grants);
    let mut data = [0u8; 64];
    data[..5].copy_from_slice(&[170, 5, 0, 0, 56]);
    data[16] = 1;
    data[32] = 2;
    let mut writes = vec![];
    let mut operations = vec![];
    let mut exchange = |packet: &[u8], accept: &dyn Fn(&[u8]) -> bool| {
        operations.push(packet[2]);
        let mut reply = match packet[2] {
            4 => glw::base_reply(),
            5 => data,
            6 => {
                writes.push((packet[9], packet[25]));
                data[17..34].copy_from_slice(&packet[9..26]);
                return None;
            }
            _ => panic!(),
        };
        reply[3] = reply[4..].iter().copied().fold(0u8, u8::wrapping_add);
        assert!(accept(&reply));
        Some(reply.to_vec())
    };
    let mut initial = (keyboard.acquisition.query.unwrap().run)(&mut exchange).unwrap();
    initial.accept(&mut observations.lock(), 1);
    let (queue, rx) = mpsc::sync_channel(1);
    let (events, results) = mpsc::sync_channel(2);
    registry.commit(binding, initial, 1).unwrap();
    let light = crate::features::lighting::Lighting {
        profile: 0,
        effects: [1, 2],
        backlight: 100,
        indicator: 100,
    };
    let cmd = || {
        DeviceCommand::SetLight(crate::features::lighting::Toggle {
            enabled: true,
            changed_seq: 1,
        })
    };
    use crate::features::Operation::{InspectStages, SetLight};
    // The reader can revoke and recover while the coordinator still sees the old snapshot.
    let (expired, mut denied) = Request::new(cmd());
    observations.lock().set_available(&[]);
    observations
        .lock()
        .set_available(&[SetLight, InspectStages]);
    let (first, received) = Request::new(cmd());
    observations.lock().set_available(&[SetLight]);
    let op = first.command.operation();
    assert_eq!(
        registry.command_target(&registry.snapshot()[0].id, binding.generation, op),
        Some(binding)
    );
    let session = Session {
        binding,
        started: std::time::Instant::now(),
        path: Default::default(),
        wake: queue.clone(),
        commands: queue,
        grants,
        worker: thread::spawn(|| {}),
    };
    session.dispatch(expired);
    session.dispatch(first);
    assert!(matches!(
        denied.try_recv(),
        Ok(Err(CommandError::Unavailable))
    ));
    let (extra, busy) = Request::new(cmd());
    session.dispatch(extra);
    assert!(matches!(busy.blocking_recv(), Ok(Err(CommandError::Busy))));
    serve(
        rx.try_iter().flatten(),
        binding,
        &events,
        &observations,
        |command, guard, obs| {
            g87_v2::toggle(&mut exchange, command, guard, obs).unwrap_or_else(Outcome::from)
        },
    );

    let Event::Completed(b, _, outcome, reply, wrote) = results.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!((b, wrote), (binding, true));
    assert!(results.try_recv().is_err());
    registry
        .commit(b, outcome.observation.unwrap(), outcome.sampled_at)
        .unwrap();
    let snapshot = serde_json::to_value(&registry.snapshot()[0]).unwrap();
    let response = serde_json::to_value(outcome.reply.as_ref().unwrap()).unwrap();
    assert_eq!(snapshot["edits"]["lighting"], 2);
    assert_eq!(response["data"]["changedSeq"], 2);
    assert_eq!(snapshot["samples"]["lighting"]["value"]["indicator"], 100);
    reply.send(outcome.reply).unwrap();
    session.join();
    assert_eq!(observations.lock().lighting.value, Some(light));
    assert_eq!(writes, [(100, 100)]);
    assert_eq!(operations, [4, 5, 4, 5, 4, 5, 6, 5, 4]);
    assert!(matches!(
        received.blocking_recv(),
        Ok(Ok(Response::Light(v))) if v.lighting==light
    ));
}
