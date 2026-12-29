use crate as calyx_engine;
use crate::net::tests::{pump_until, setup_spawn_harness, spawn_from_client};
use crate::net::{Departure, GameChannel, GameMessage, NetEvent, NetMessage, Relay, RelayTarget};
use crate::scene::GameObject;
use crate::test_support::NetworkTestHarness as TestHarness;
use crate::utils::TypeUuid;
use renet::ClientId;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// A game's message enum, routed per value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TypeUuid)]
#[uuid = "4f1d2c7e-8b3a-4e5f-9c6d-1a2b3c4d5e6f"]
enum LobbyMessage {
    /// Host to every client.
    Announce(u32),
    /// Client to the host.
    Join(String),
    /// Host to one client, sent with `send_via`.
    Welcome(u32),
    /// Owner of an object to every other peer, sent with `send_via`.
    Moved(u32),
}

impl NetMessage for LobbyMessage {
    fn relay(&self) -> Relay {
        match self {
            Self::Join(_) => Relay::ToHost,
            _ => Relay::ToAll,
        }
    }
}

/// A second message type, which a `receive` of the first leaves waiting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TypeUuid)]
#[uuid = "9a8b7c6d-5e4f-4a3b-8c2d-1e0f9a8b7c6d"]
struct Chat(String);

impl NetMessage for Chat {
    fn relay(&self) -> Relay {
        Relay::ToHost
    }
}

/// Every `LobbyMessage` each peer received, the host first.
struct Inboxes(Vec<Vec<(ClientId, LobbyMessage)>>);

impl Inboxes {
    fn new(harness: &TestHarness) -> Self {
        Self(vec![Vec::new(); harness.contexts.len()])
    }

    fn host(&self) -> &[(ClientId, LobbyMessage)] {
        &self.0[0]
    }

    fn client(&self, index: usize) -> &[(ClientId, LobbyMessage)] {
        &self.0[index + 1]
    }

    /// Pumps every peer, reading its messages each round, until `done`
    /// holds or the attempts run out.
    fn pump_until(
        &mut self,
        harness: &mut TestHarness,
        mut done: impl FnMut(&Self) -> bool,
    ) -> bool {
        for _ in 0..400 {
            harness.pump();
            for (inbox, ctx) in self.0.iter_mut().zip(&mut harness.contexts) {
                inbox.extend(ctx.resources.network.receive::<LobbyMessage>());
            }
            if done(self) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }
}

/// A host and two connected clients that know their ids.
fn connected_harness() -> TestHarness {
    let mut harness = TestHarness::new(2);
    assert!(harness.wait_connected(), "not all clients connected");
    assert!(
        pump_until(&mut harness, |h| (0..h.client_count()).all(|i| h
            .client(i)
            .resources
            .network
            .local_id()
            .is_some())),
        "not every client learned its id"
    );
    harness
}

fn host_id(harness: &TestHarness) -> ClientId {
    harness.host().resources.network.local_id().unwrap()
}

fn client_id(harness: &TestHarness, index: usize) -> ClientId {
    harness.client(index).resources.network.local_id().unwrap()
}

/// Sends a `Join` marker from client `index` and pumps until the host has
/// it. Messages are handled in order, so the host has handled everything
/// the client sent before it.
fn host_receives_marker(inboxes: &mut Inboxes, harness: &mut TestHarness, index: usize) {
    let marker = LobbyMessage::Join(format!("marker from {index}"));
    assert!(harness
        .client_mut(index)
        .resources
        .network
        .send(marker.clone()));
    assert!(
        inboxes.pump_until(harness, |i| i.host().iter().any(|(_, m)| *m == marker)),
        "the host never received the marker"
    );
}

/// Sends an `Announce` marker from the host and pumps until every client
/// has it, so each client has received everything relayed before it.
fn clients_receive_marker(inboxes: &mut Inboxes, harness: &mut TestHarness) {
    let marker = LobbyMessage::Announce(u32::MAX);
    assert!(harness.host_mut().resources.network.send(marker.clone()));
    assert!(
        inboxes.pump_until(harness, |i| (0..2)
            .all(|c| i.client(c).iter().any(|(_, m)| *m == marker))),
        "a client never received the marker"
    );
}

fn without_markers(messages: &[(ClientId, LobbyMessage)]) -> Vec<(ClientId, LobbyMessage)> {
    messages
        .iter()
        .filter(|(_, m)| {
            !matches!(m, LobbyMessage::Announce(u32::MAX))
                && !matches!(m, LobbyMessage::Join(name) if name.starts_with("marker"))
        })
        .cloned()
        .collect()
}

#[test]
fn to_all_from_the_host_reaches_every_client() {
    let mut harness = connected_harness();
    let host = host_id(&harness);
    let mut inboxes = Inboxes::new(&harness);

    assert!(harness
        .host_mut()
        .resources
        .network
        .send(LobbyMessage::Announce(1)));
    assert!(
        inboxes.pump_until(&mut harness, |i| (0..2).all(|c| !i.client(c).is_empty())),
        "a client never received the broadcast"
    );
    for index in 0..2 {
        assert_eq!(inboxes.client(index), [(host, LobbyMessage::Announce(1))]);
    }
    assert!(
        inboxes.host().is_empty(),
        "the host received its own broadcast"
    );
}

#[test]
fn to_all_from_a_client_is_refused() {
    let mut harness = connected_harness();
    let mut inboxes = Inboxes::new(&harness);

    assert!(harness
        .client_mut(0)
        .resources
        .network
        .send(LobbyMessage::Announce(2)));
    host_receives_marker(&mut inboxes, &mut harness, 0);
    clients_receive_marker(&mut inboxes, &mut harness);

    for messages in &inboxes.0 {
        assert!(
            without_markers(messages).is_empty(),
            "a client's ToAll message was delivered: {messages:?}"
        );
    }
}

#[test]
fn to_host_reaches_only_the_host() {
    let mut harness = connected_harness();
    let sender = client_id(&harness, 0);
    let mut inboxes = Inboxes::new(&harness);

    let join = LobbyMessage::Join(String::from("ada"));
    assert!(harness.client_mut(0).resources.network.send(join.clone()));
    assert!(
        inboxes.pump_until(&mut harness, |i| !i.host().is_empty()),
        "the host never received the request"
    );
    assert_eq!(inboxes.host(), [(sender, join)]);

    // Everything the host relayed before the marker has reached the clients.
    clients_receive_marker(&mut inboxes, &mut harness);
    for index in 0..2 {
        assert!(
            without_markers(inboxes.client(index)).is_empty(),
            "a ToHost message reached client {index}"
        );
    }
}

#[test]
fn to_host_from_the_host_is_delivered_to_itself() {
    let mut harness = connected_harness();
    let host = host_id(&harness);
    let mut inboxes = Inboxes::new(&harness);

    let join = LobbyMessage::Join(String::from("host"));
    assert!(harness.host_mut().resources.network.send(join.clone()));
    assert!(inboxes.pump_until(&mut harness, |i| !i.host().is_empty()));
    assert_eq!(inboxes.host(), [(host, join)]);
}

#[test]
fn to_peer_from_the_host_reaches_only_that_peer() {
    let mut harness = connected_harness();
    let host = host_id(&harness);
    let target = client_id(&harness, 1);
    let mut inboxes = Inboxes::new(&harness);

    assert!(harness
        .host_mut()
        .resources
        .network
        .send_via(Relay::ToPeer(target), LobbyMessage::Welcome(3)));
    clients_receive_marker(&mut inboxes, &mut harness);

    assert_eq!(
        without_markers(inboxes.client(1)),
        [(host, LobbyMessage::Welcome(3))]
    );
    assert!(without_markers(inboxes.client(0)).is_empty());
    assert!(inboxes.host().is_empty());
}

#[test]
fn to_peer_from_a_client_is_refused() {
    let mut harness = connected_harness();
    let target = client_id(&harness, 1);
    let mut inboxes = Inboxes::new(&harness);

    assert!(harness
        .client_mut(0)
        .resources
        .network
        .send_via(Relay::ToPeer(target), LobbyMessage::Welcome(4)));
    host_receives_marker(&mut inboxes, &mut harness, 0);
    clients_receive_marker(&mut inboxes, &mut harness);

    for messages in &inboxes.0 {
        assert!(
            without_markers(messages).is_empty(),
            "a client's ToPeer message was delivered: {messages:?}"
        );
    }
}

/// The game object carrying network object `network_object_id` in the
/// current scene of `harness`'s context `context`.
fn copy_of(harness: &TestHarness, context: usize, network_object_id: u64) -> GameObject {
    let scene = harness.contexts[context].scenes.current_scene();
    scene
        .objects()
        .find(|&go| {
            scene
                .read_component::<crate::net::ComponentNetworkObject, _, _>(go, |c| {
                    c.id == network_object_id
                })
                .unwrap_or(false)
        })
        .expect("the peer holds no copy of the object")
}

#[test]
fn to_owner_of_reaches_every_other_peer_and_is_refused_from_non_owners() {
    let (mut harness, prefab_refs) = setup_spawn_harness("net_game_message_owner_prefab");
    let owner = client_id(&harness, 0);
    let (owned, network_object_id) = spawn_from_client(&mut harness, 0, prefab_refs[1].clone());
    assert!(
        pump_until(&mut harness, |h| h.contexts.iter().all(|ctx| {
            crate::net::tests::has_network_object(ctx.scenes.current_scene(), network_object_id)
        })),
        "the spawn did not reach every peer"
    );
    let mut inboxes = Inboxes::new(&harness);

    // The owner's message reaches the host and the other client.
    assert!(harness
        .client_mut(0)
        .resources
        .network
        .send_via(Relay::ToOwnerOf(owned), LobbyMessage::Moved(5)));
    assert!(
        inboxes.pump_until(&mut harness, |i| !i.host().is_empty()
            && !i.client(1).is_empty()),
        "the owner's message did not reach every other peer"
    );
    assert_eq!(inboxes.host(), [(owner, LobbyMessage::Moved(5))]);
    assert_eq!(inboxes.client(1), [(owner, LobbyMessage::Moved(5))]);
    assert!(
        inboxes.client(0).is_empty(),
        "the owner received its own message"
    );

    // A non-owner's peer refuses to send one for the object...
    let host_copy = copy_of(&harness, 0, network_object_id);
    harness
        .host_mut()
        .resources
        .network
        .send_via(Relay::ToOwnerOf(host_copy), LobbyMessage::Moved(6));
    // ...and the server refuses one a modified client sends anyway.
    let non_owner = client_id(&harness, 1);
    harness
        .client_mut(1)
        .resources
        .network
        .client
        .send_message(&GameMessage::Custom {
            from_client_id: non_owner,
            channel: GameChannel::ReliableOrdered,
            target: RelayTarget::ToOwnerOf(network_object_id),
            kind: LobbyMessage::type_uuid(),
            payload: bincode::serde::encode_to_vec(
                LobbyMessage::Moved(7),
                bincode::config::standard(),
            )
            .unwrap(),
        })
        .unwrap();
    host_receives_marker(&mut inboxes, &mut harness, 1);
    clients_receive_marker(&mut inboxes, &mut harness);

    for messages in &inboxes.0 {
        let moved: Vec<_> = without_markers(messages)
            .into_iter()
            .filter(|(_, m)| *m != LobbyMessage::Moved(5))
            .collect();
        assert!(
            moved.is_empty(),
            "a non-owner's message was delivered: {moved:?}"
        );
    }
}

#[test]
fn a_spoofed_host_message_is_refused() {
    let mut harness = connected_harness();
    let host = host_id(&harness);
    let mut inboxes = Inboxes::new(&harness);

    // A modified client claims the host's id to broadcast.
    harness
        .client_mut(0)
        .resources
        .network
        .client
        .send_message(&GameMessage::Custom {
            from_client_id: host,
            channel: GameChannel::ReliableOrdered,
            target: RelayTarget::ToAll,
            kind: LobbyMessage::type_uuid(),
            payload: bincode::serde::encode_to_vec(
                LobbyMessage::Announce(8),
                bincode::config::standard(),
            )
            .unwrap(),
        })
        .unwrap();
    host_receives_marker(&mut inboxes, &mut harness, 0);
    clients_receive_marker(&mut inboxes, &mut harness);

    for messages in &inboxes.0 {
        assert!(without_markers(messages).is_empty(), "{messages:?}");
    }
}

#[test]
fn messages_of_another_type_wait_to_be_received() {
    let mut harness = connected_harness();
    let sender = client_id(&harness, 0);
    let mut inboxes = Inboxes::new(&harness);

    let chat = Chat(String::from("hello"));
    assert!(harness.client_mut(0).resources.network.send(chat.clone()));
    host_receives_marker(&mut inboxes, &mut harness, 0);

    // Reading `LobbyMessage` every round left the chat waiting.
    assert_eq!(
        harness.host_mut().resources.network.receive::<Chat>(),
        [(sender, chat)]
    );
    assert!(harness
        .host_mut()
        .resources
        .network
        .receive::<Chat>()
        .is_empty());
}

#[test]
fn sending_before_joining_a_session_fails() {
    let mut harness = TestHarness::new(1);
    assert!(!harness
        .client_mut(0)
        .resources
        .network
        .send(LobbyMessage::Join(String::from("early"))));
}

#[test]
fn peers_learn_ids_and_connection_events() {
    let mut harness = connected_harness();
    let host = host_id(&harness);
    let (first, second) = (client_id(&harness, 0), client_id(&harness, 1));

    let host_network = &mut harness.host_mut().resources.network;
    assert!(host_network.is_host());
    assert_eq!(host_network.host_id(), Some(host));
    let mut host_peers = host_network.peers();
    host_peers.sort();
    let mut clients = vec![first, second];
    clients.sort();
    assert_eq!(host_peers, clients);
    let mut host_events = host_network.take_events();
    host_events.sort_by_key(|e| format!("{e:?}"));
    let mut joined: Vec<_> = clients
        .iter()
        .map(|&peer| NetEvent::PeerConnected { peer })
        .collect();
    joined.sort_by_key(|e| format!("{e:?}"));
    assert_eq!(host_events, joined);

    for (index, other) in [(0, second), (1, first)] {
        let network = &mut harness.client_mut(index).resources.network;
        assert!(!network.is_host());
        assert_eq!(network.host_id(), Some(host));
        let peers = network.peers();
        assert!(peers.contains(&host) && peers.contains(&other), "{peers:?}");
        assert!(network.take_events().contains(&NetEvent::Connected));
    }

    // A client that leaves is reported to the host and the other client.
    harness.client_mut(1).resources.network = Default::default();
    let left = NetEvent::PeerDisconnected {
        peer: second,
        why: Departure::Left,
    };
    let mut seen = [false; 2];
    for _ in 0..400 {
        harness.pump();
        seen[0] |= harness
            .host_mut()
            .resources
            .network
            .take_events()
            .contains(&left);
        seen[1] |= harness
            .client_mut(0)
            .resources
            .network
            .take_events()
            .contains(&left);
        if seen == [true, true] {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(seen, [true, true], "a peer missed the departure");

    // A host that stops is reported to its clients.
    harness.host_mut().resources.network = Default::default();
    let mut disconnected = false;
    for _ in 0..400 {
        harness.pump();
        disconnected |= harness
            .client_mut(0)
            .resources
            .network
            .take_events()
            .contains(&NetEvent::Disconnected {
                why: Departure::Left,
            });
        if disconnected {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(disconnected, "the client never learned the host stopped");
}

/// State that the next message replaces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TypeUuid)]
#[uuid = "5d2e8f41-7c3a-4b96-a1d8-0e4f6b9c2a73"]
struct Position(u32);

impl NetMessage for Position {
    fn channel(&self) -> GameChannel {
        GameChannel::Unreliable
    }
}

#[test]
fn a_message_travels_on_the_channel_its_type_names() {
    let channel = |outgoing: Option<super::OutgoingMessage>| {
        let outgoing = outgoing.unwrap();
        GameMessage::Custom {
            from_client_id: 1,
            target: RelayTarget::ToAll,
            channel: outgoing.channel,
            kind: outgoing.kind,
            payload: outgoing.payload,
        }
        .channel()
    };
    let position = super::encode(Relay::ToAll, &Position(1));
    assert_eq!(channel(position), GameChannel::Unreliable);
    let chat = super::encode(Relay::ToHost, &Chat("hi".into()));
    assert_eq!(channel(chat), GameChannel::ReliableOrdered);
}
