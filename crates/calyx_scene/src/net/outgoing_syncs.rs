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
pub(crate) const REMINDS: AbsoluteTime = 0.5;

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
    /// How many ticks there were.
    ticks: u64,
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

    /// How many ticks have sent what was there. Whoever hands values over can tell by it
    /// whether the last one has left.
    pub(crate) fn ticks(&self) -> u64 {
        self.ticks
    }

    /// The messages of this tick from the peer `from_client_id`.
    pub(crate) fn tick(&mut self, from_client_id: ClientId) -> Vec<GameMessage> {
        self.ticks += 1;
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
mod tests;
