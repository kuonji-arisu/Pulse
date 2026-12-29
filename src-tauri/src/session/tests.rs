use super::*;
#[test]
fn t12_single_query_ignores_unrelated_reply() {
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
                    buf[..5].copy_from_slice(&[170, 5, 0, 28, 56]);
                    buf[40] = 228;
                }
                Some(64)
            },
            |_| true,
        )
        .unwrap();
    assert_eq!((writes, reads), (1, 2));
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
        command::{DeviceCommand, Outcome, Response},
        core::identity::{EndpointId, Route},
        features::Operation,
    };
    let binding = Binding {
        route: Route {
            endpoint: EndpointId::from_path(b"mock"),
            address: Some(1),
        },
        generation: 1,
    };
    let observations = Observations::default();
    observations.lock().available = &[Operation::SetLight];
    let (queue, rx) = mpsc::sync_channel(2);
    let (events, results) = mpsc::sync_channel(2);
    let lease = Arc::new(());
    let (first, received) = Request::new(DeviceCommand::SetLight(45));
    let (expired, denied) = Request::new(DeviceCommand::SetLight(70));
    queue.send((first, Arc::downgrade(&lease))).unwrap();
    queue.send((expired, std::sync::Weak::new())).unwrap();
    drop(queue);
    let mut writes = vec![];
    serve(rx, binding, &events, &observations, |command, guard, _| {
        let DeviceCommand::SetLight(value) = command else {
            panic!()
        };
        guard.before_write().unwrap();
        writes.push(value);
        Outcome {
            reply: Ok(Response::Light(value)),
            sequence: 0,
            sampled_at: 0,
            observation: None,
        }
    });
    for expected in [true, false] {
        let Event::Completed(b, _, outcome, reply, wrote) = results.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!((b, wrote), (binding, expected));
        reply.send(outcome.reply).unwrap();
    }
    assert_eq!(writes, [45]);
    assert!(matches!(
        received.blocking_recv(),
        Ok(Ok(Response::Light(45)))
    ));
    assert!(matches!(
        denied.blocking_recv(),
        Ok(Err(CommandError::Unavailable))
    ));
}
