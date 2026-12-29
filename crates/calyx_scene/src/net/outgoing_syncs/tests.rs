use super::*;
use uuid::Uuid;

const TICK: f64 = 1.0 / 30.0;

fn route(id: u64) -> MessageRoute {
    MessageRoute {
        network_object_id: id,
        component_uuid: Uuid::from_u128(7),
    }
}

/// The times and the first bytes of what leaves in this tick.
fn leaves(syncs: &mut OutgoingSyncs) -> Vec<(f64, u8)> {
    let messages = syncs.tick(1).into_iter().flat_map(GameMessage::split);
    let read = messages.map(|message| match message {
        GameMessage::SyncComponent { time, data, .. } => (time, data[0]),
        other => panic!("{other:?} is no sync"),
    });
    read.collect()
}

#[test]
fn a_tick_sends_the_latest_value_of_each_component() {
    let mut syncs = OutgoingSyncs::default();
    for frame in 0..5u8 {
        syncs.put(route(1), 0.01 * f64::from(frame), vec![frame]);
    }
    syncs.put(route(2), 0.04, vec![9]);
    let mut sent = leaves(&mut syncs);
    sent.sort_by_key(|(_, value)| *value);
    assert_eq!(sent, [(0.04, 4), (0.04, 9)]);
    assert_eq!(leaves(&mut syncs), [], "there was no update since");
}

#[test]
fn a_value_that_stays_the_same_is_sent_now_and_then() {
    let mut syncs = OutgoingSyncs::default();
    let mut sent = Vec::new();
    for tick in 0..60 {
        syncs.put(route(1), TICK * f64::from(tick), vec![3]);
        sent.extend(leaves(&mut syncs));
    }
    assert_eq!(sent.len(), 4, "{sent:?} in two seconds");
}

#[test]
fn a_value_that_begins_to_change_says_until_when_it_did_not() {
    let mut syncs = OutgoingSyncs::default();
    let mut sent = Vec::new();
    for tick in 0..12u8 {
        let value = tick.saturating_sub(9);
        syncs.put(route(1), TICK * f64::from(tick), vec![value]);
        sent.extend(leaves(&mut syncs));
    }
    let at = |tick: u8| TICK * f64::from(tick);
    assert_eq!(sent, [(at(0), 0), (at(9), 0), (at(10), 1), (at(11), 2)]);
}

#[test]
fn many_values_go_together_in_messages_that_fit_into_a_packet() {
    let object = |number: u64| route((3 << 32) | number);
    let sample = |time| Sample {
        time,
        data: vec![7; 40],
    };
    let samples = (0..90u64).map(|number| (object(number), sample(1.5)));
    // One more at another time, as when it begins to move.
    let samples: Vec<_> = samples.chain([(object(5), sample(1.4))]).collect();
    let messages = grouped(1, samples.clone());
    let config = bincode::config::standard();
    let sizes = messages.iter().map(|message| {
        bincode::serde::encode_to_vec(message, config)
            .unwrap()
            .len()
    });
    let sizes: Vec<_> = sizes.collect();
    assert!(sizes.iter().all(|size| *size <= 1200), "{sizes:?}");
    // Alone each of them takes 85 bytes.
    assert!(sizes.iter().sum::<usize>() < 91 * 46, "{sizes:?}");

    let split = messages.into_iter().flat_map(GameMessage::split);
    let split = split.map(|message| match message {
        GameMessage::SyncComponent {
            time,
            from_client_id: 1,
            network_object_id,
            component_uuid,
            data,
        } => {
            let route = MessageRoute {
                network_object_id,
                component_uuid,
            };
            (route, Sample { time, data })
        }
        other => panic!("{other:?} is no sync of the peer"),
    });
    let mut split: Vec<_> = split.collect();
    let order =
        |(route, sample): &(MessageRoute, Sample)| (route.network_object_id, sample.time.to_bits());
    split.sort_by_key(order);
    let mut expected = samples;
    expected.sort_by_key(order);
    assert_eq!(split, expected);
}

#[test]
fn what_is_gone_is_forgotten() {
    let mut syncs = OutgoingSyncs::default();
    syncs.put(route(1), 0.0, vec![0]);
    syncs.tick(1);
    syncs.put(route(2), 9.0, vec![0]);
    syncs.tick(1);
    assert_eq!(syncs.components.len(), 1);
}
