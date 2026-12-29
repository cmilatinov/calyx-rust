//! The values of this peer's synchronized components on their way to the others.
//!
//! A component hands its value over in every update, and a peer may have hundreds of
//! updates a second. What leaves is one value of each component for each network tick,
//! and of one that stays the same only one now and then. Otherwise the host of many
//! objects sends more than a connection takes. renet then drops the rest without a
//! word, and always that of the same objects.

use crate::core::AbsoluteTime;
use crate::net::{network_id_range, GameMessage, MessageRoute};
use renet::ClientId;
use std::collections::{BTreeMap, HashMap};

/// How often a value that stays the same is sent, in seconds. The last change may have
/// been lost.
const REMINDS: AbsoluteTime = 0.5;

/// After how many seconds without an update a component is forgotten.
const FORGETS: AbsoluteTime = 5.0;

/// How many bytes the values of one message have at most. It fits into a packet, as one
/// that takes two is lost if either is.
const GROUP: usize = 1100;

/// How many bytes a value takes besides its data: the object's number and the length.
const OVERHEAD: usize = 6;

/// A value, and what its owner's clock read then.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Sample {
    pub time: AbsoluteTime,
    pub data: Vec<u8>,
}

/// The messages that tell the values of the peer `from_client_id` in as few bytes as
/// possible.
pub(crate) fn grouped(
    from_client_id: ClientId,
    samples: impl IntoIterator<Item = (MessageRoute, Sample)>,
) -> Vec<GameMessage> {
    let mut groups: BTreeMap<_, Vec<(u32, Vec<u8>)>> = BTreeMap::new();
    for (route, Sample { time, data }) in samples {
        let id = route.network_object_id;
        let key = (time.to_bits(), route.component_uuid, network_id_range(id));
        groups.entry(key).or_default().push((id as u32, data));
    }
    let mut messages = Vec::new();
    for ((time, component_uuid, id_range), values) in groups {
        let mut message = |values| {
            messages.push(GameMessage::SyncGroup {
                time: AbsoluteTime::from_bits(time),
                from_client_id,
                component_uuid,
                id_range,
                values,
            });
        };
        let (mut part, mut size) = (Vec::new(), 0);
        for (number, data) in values {
            let takes = OVERHEAD + data.len();
            if size + takes > GROUP && !part.is_empty() {
                message(std::mem::take(&mut part));
                size = 0;
            }
            size += takes;
            part.push((number, data));
        }
        message(part);
    }
    messages
}

#[derive(Debug)]
struct Outgoing {
    latest: Sample,
    /// Whether it is newer than the last tick.
    is_new: bool,
    /// The last one that the others got.
    sent: Option<Sample>,
    /// The latest one at the last tick.
    before: Option<Sample>,
}

/// What each synchronized component of this peer has to send.
#[derive(Debug, Default)]
pub(crate) struct OutgoingSyncs {
    components: HashMap<MessageRoute, Outgoing>,
}

impl OutgoingSyncs {
    /// Takes the value of a component when its owner's clock reads `time`, in place of
    /// one that has not left yet.
    pub(crate) fn put(&mut self, route: MessageRoute, time: AbsoluteTime, data: Vec<u8>) {
        let latest = Sample { time, data };
        match self.components.get_mut(&route) {
            Some(outgoing) => {
                outgoing.latest = latest;
                outgoing.is_new = true;
            }
            None => {
                let outgoing = Outgoing {
                    latest,
                    is_new: true,
                    sent: None,
                    before: None,
                };
                self.components.insert(route, outgoing);
            }
        }
    }

    /// The messages of this tick from the peer `from_client_id`.
    pub(crate) fn tick(&mut self, from_client_id: ClientId) -> Vec<GameMessage> {
        let times = self.components.values().map(|it| it.latest.time);
        let now = times.fold(AbsoluteTime::NEG_INFINITY, AbsoluteTime::max);
        self.components
            .retain(|_, outgoing| now - outgoing.latest.time < FORGETS);
        let mut samples = Vec::new();
        for (route, outgoing) in &mut self.components {
            if !std::mem::take(&mut outgoing.is_new) {
                continue;
            }
            let Outgoing {
                latest,
                sent,
                before,
                ..
            } = outgoing;
            let is_same = sent.as_ref().is_some_and(|sent| sent.data == latest.data);
            let is_due = |sent: &Sample| latest.time - sent.time >= REMINDS;
            if !is_same || sent.as_ref().is_some_and(is_due) {
                // It begins to change only now. Whoever shows it would otherwise think
                // that it did so ever since the last message.
                let rested = before.take().filter(|before| {
                    !is_same && sent.as_ref().is_some_and(|sent| sent.time < before.time)
                });
                samples.extend(rested.map(|rested| (*route, rested)));
                samples.push((*route, latest.clone()));
                *sent = Some(latest.clone());
            }
            *before = Some(latest.clone());
        }
        grouped(from_client_id, samples)
    }

    /// Forgets everything, as in another session nobody knows any of it.
    pub(crate) fn clear(&mut self) {
        self.components.clear();
    }
}

#[cfg(test)]
mod tests {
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
        let order = |(route, sample): &(MessageRoute, Sample)| {
            (route.network_object_id, sample.time.to_bits())
        };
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
}
