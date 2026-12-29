//! Game network messages: the [`NetMessage`] seam a game sends its own typed
//! messages through, their per-value [`Relay`], and the connection
//! [`NetEvent`]s a game observes.
//!
//! On the wire a game message is one engine [`GameMessage::Custom`] carrying
//! the message type's UUID, its [`RelayTarget`] and its bincode payload, so
//! [`Network`](crate::net::Network) stays non-generic: the editor holds it
//! across the project assembly boundary without knowing the game's types.

use crate::net::replication::{find_network_object, ReplicationContext};
use crate::net::{
    ComponentNetworkObject, Departure, GameChannel, GameMessage, MessageHandler,
    MessageHandlerResult, MessageSender, NetworkObjectId,
};
use crate::scene::GameObject;
use crate::utils::TypeUuid;
use renet::ClientId;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use uuid::Uuid;

/// A message type a game sends over the network with
/// [`Network::send`](crate::net::Network::send) and reads with
/// [`Network::receive`](crate::net::Network::receive).
///
/// ```
/// # extern crate calyx_scene as calyx_engine;
/// use calyx_engine::net::{NetMessage, Network, Relay};
/// use calyx_engine::utils::TypeUuid;
/// use serde::{Deserialize, Serialize};
///
/// #[derive(Serialize, Deserialize, TypeUuid)]
/// #[uuid = "0d6c9a35-3c2b-4f0e-9a41-6f2f5d6f4b00"]
/// enum LobbyMessage {
///     Join { name: String },
///     Started,
/// }
///
/// impl NetMessage for LobbyMessage {
///     fn relay(&self) -> Relay {
///         match self {
///             Self::Join { .. } => Relay::ToHost,
///             Self::Started => Relay::ToAll,
///         }
///     }
/// }
///
/// fn lobby(network: &mut Network) {
///     network.send(LobbyMessage::Join { name: "ada".into() });
///     for (sender, message) in network.receive::<LobbyMessage>() {
///         match message {
///             LobbyMessage::Join { .. } => {
///                 network.send_via(Relay::ToPeer(sender), LobbyMessage::Started);
///             }
///             LobbyMessage::Started => {}
///         }
///     }
/// }
/// ```
///
/// Messages are keyed on the wire by the type's UUID, so a type needs
/// [`TypeUuid`] and serde's traits:
///
/// ```compile_fail,E0277
/// # extern crate calyx_scene as calyx_engine;
/// use calyx_engine::net::NetMessage;
/// use serde::{Deserialize, Serialize};
///
/// #[derive(Serialize, Deserialize)]
/// enum NoUuid { Ping }
/// impl NetMessage for NoUuid {}
/// ```
///
/// ```compile_fail,E0277
/// # extern crate calyx_scene as calyx_engine;
/// use calyx_engine::net::NetMessage;
/// use calyx_engine::utils::TypeUuid;
///
/// #[derive(TypeUuid)]
/// #[uuid = "0d6c9a35-3c2b-4f0e-9a41-6f2f5d6f4b01"]
/// enum NoSerde { Ping }
/// impl NetMessage for NoSerde {}
/// ```
///
/// A game normally declares one enum of all its messages, but may declare
/// several; [`Network::receive`](crate::net::Network::receive) reads one type
/// at a time, so messages of different types are not ordered against each
/// other.
pub trait NetMessage: TypeUuid + Serialize + DeserializeOwned + Send + 'static {
    /// Where this value goes, which the server enforces: see [`Relay`].
    fn relay(&self) -> Relay {
        Relay::ToAll
    }

    /// How this value travels: reliably and in order, unless a message type
    /// says otherwise. State that the next message replaces travels better on
    /// [`GameChannel::Unreliable`], where a lost message holds up none after
    /// it. Such messages may arrive late, twice or not at all.
    fn channel(&self) -> GameChannel {
        GameChannel::ReliableOrdered
    }
}

/// Route of one game message value, checked by the server before it relays.
///
/// The server refuses, with a log line, a host-only route from a client and
/// an owner route from a peer that does not own the object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relay {
    /// From the host to every client. Host-only.
    ToAll,
    /// From any peer to the host only; no other client ever receives it. A
    /// host sending it delivers it to itself.
    ToHost,
    /// From the host to the one peer with this id. Host-only. A host
    /// addressing itself delivers it to itself.
    ToPeer(ClientId),
    /// From the owner of this network object to every other peer, the host
    /// included. Only the object's owner may send it; an object without a
    /// [`ComponentNetworkObject`] cannot be named.
    ToOwnerOf(GameObject),
}

/// [`Relay`] as it travels, with the object named by its network id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelayTarget {
    /// See [`Relay::ToAll`].
    ToAll,
    /// See [`Relay::ToHost`].
    ToHost,
    /// See [`Relay::ToPeer`].
    ToPeer(ClientId),
    /// See [`Relay::ToOwnerOf`].
    ToOwnerOf(NetworkObjectId),
}

/// A connection change, read with
/// [`Network::take_events`](crate::net::Network::take_events).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetEvent {
    /// This client joined the session: its
    /// [`local_id`](crate::net::Network::local_id) and
    /// [`host_id`](crate::net::Network::host_id) are now known.
    Connected,
    /// Another peer joined the session.
    PeerConnected { peer: ClientId },
    /// Another peer left the session or was lost.
    PeerDisconnected { peer: ClientId, why: Departure },
    /// This client lost its connection to the host, or never made it. A host
    /// gets this when Steam could not open its lobby. Either way the peer is
    /// no longer in a Steam lobby.
    Disconnected { why: Departure },
}

/// Most game messages kept unread before the oldest is dropped.
const INBOX_CAPACITY: usize = 4096;

/// A game message delivered to this peer, still encoded.
#[derive(Debug)]
struct ReceivedMessage {
    sender: ClientId,
    kind: Uuid,
    payload: Vec<u8>,
}

/// Game messages and connection events waiting for the game to read them.
///
/// Unlike the engine's [`MessageQueue`](crate::net::MessageQueue), whose
/// messages expire every tick, these wait until the game reads them, so a
/// message that arrives while no system reads its type is not lost.
#[derive(Debug, Default)]
pub(crate) struct GameInbox {
    messages: VecDeque<ReceivedMessage>,
    events: Vec<NetEvent>,
}

impl GameInbox {
    /// Keeps a delivered message, dropping the oldest one past
    /// [`INBOX_CAPACITY`].
    pub(crate) fn push_message(&mut self, sender: ClientId, kind: Uuid, payload: Vec<u8>) {
        if self.messages.len() >= INBOX_CAPACITY {
            if let Some(dropped) = self.messages.pop_front() {
                log::warn!(
                    "Dropped an unread game message of type {}: {INBOX_CAPACITY} messages \
                     are waiting to be received",
                    dropped.kind
                );
            }
        }
        self.messages.push_back(ReceivedMessage {
            sender,
            kind,
            payload,
        });
    }

    /// Records a connection change.
    pub(crate) fn push_event(&mut self, event: NetEvent) {
        self.events.push(event);
    }

    /// Removes and decodes every waiting message of type `M`, in arrival
    /// order, with its sender. A message that does not decode is dropped
    /// with a log line.
    pub(crate) fn take<M: NetMessage>(&mut self) -> Vec<(ClientId, M)> {
        let kind = M::type_uuid();
        let mut taken = Vec::new();
        self.messages.retain_mut(|received| {
            if received.kind != kind {
                return true;
            }
            match bincode::serde::decode_from_slice::<M, _>(
                &received.payload,
                bincode::config::standard(),
            ) {
                Ok((message, _)) => taken.push((received.sender, message)),
                Err(e) => log::error!("Failed to decode game message of type {kind}: {e}"),
            }
            false
        });
        taken
    }

    /// Removes the connection changes recorded since the last call.
    pub(crate) fn take_events(&mut self) -> Vec<NetEvent> {
        std::mem::take(&mut self.events)
    }

    /// Forgets every waiting message and event.
    pub(crate) fn clear(&mut self) {
        self.messages.clear();
        self.events.clear();
    }
}

/// A game message the local peer sent, sent on by the next
/// [`Network::update_scene`](crate::net::Network::update_scene), which has
/// the scene to resolve a [`Relay::ToOwnerOf`] object in.
#[derive(Debug)]
pub(crate) struct OutgoingMessage {
    pub(crate) relay: Relay,
    pub(crate) channel: GameChannel,
    pub(crate) kind: Uuid,
    pub(crate) payload: Vec<u8>,
}

/// Encodes `message` for the wire.
pub(crate) fn encode<M: NetMessage>(relay: Relay, message: &M) -> Option<OutgoingMessage> {
    match bincode::serde::encode_to_vec(message, bincode::config::standard()) {
        Ok(payload) => Some(OutgoingMessage {
            relay,
            channel: message.channel(),
            kind: M::type_uuid(),
            payload,
        }),
        Err(e) => {
            log::error!(
                "Failed to encode game message of type {}: {e}",
                M::type_uuid()
            );
            None
        }
    }
}

/// Sends the local peer's waiting messages: a client to the server, a host
/// through the same route checks as a client's message.
pub(crate) fn send_outgoing(context: &mut ReplicationContext, outgoing: Vec<OutgoingMessage>) {
    let Some(local_id) = *context.local_id else {
        if !outgoing.is_empty() {
            log::warn!(
                "Dropped {} game messages sent before this peer joined a session",
                outgoing.len()
            );
        }
        return;
    };
    for OutgoingMessage {
        relay,
        channel,
        kind,
        payload,
    } in outgoing
    {
        let target = match relay {
            Relay::ToAll => RelayTarget::ToAll,
            Relay::ToHost => RelayTarget::ToHost,
            Relay::ToPeer(peer) => RelayTarget::ToPeer(peer),
            Relay::ToOwnerOf(game_object) => {
                let Some((network_object_id, owner_id)) = context
                    .scene
                    .read_component::<ComponentNetworkObject, _, _>(game_object, |c| {
                        (c.id, c.owner_id)
                    })
                else {
                    log::warn!(
                        "Refusing to send game message of type {kind}: its ToOwnerOf object \
                         is not a network object"
                    );
                    continue;
                };
                if owner_id != local_id {
                    log::warn!(
                        "Refusing to send game message of type {kind} as the owner of network \
                         object {network_object_id}, which belongs to {}",
                        context.player(owner_id)
                    );
                    continue;
                }
                RelayTarget::ToOwnerOf(network_object_id)
            }
        };
        let message = GameMessage::Custom {
            from_client_id: local_id,
            target,
            channel,
            kind,
            payload,
        };
        if context.server.is_some() {
            relay_on_server(context, local_id, &message);
        } else if let Err(e) = context.client.send_message(&message) {
            log::warn!("Failed to send game message of type {kind}: {e}");
        }
    }
}

/// Checks the route of a game message from `acting_client_id` on the
/// server, then delivers it to the host and relays it to the clients it
/// names. A refused message reaches no one, and is logged.
fn relay_on_server(
    context: &mut ReplicationContext,
    acting_client_id: ClientId,
    message: &GameMessage,
) {
    let GameMessage::Custom {
        target,
        kind,
        payload,
        ..
    } = message
    else {
        return;
    };
    let Some(host_id) = *context.local_id else {
        return;
    };
    let from_host = acting_client_id == host_id;
    let sender = context.player(acting_client_id);
    let refuse = |reason: &str| {
        log::warn!("Refused game message of type {kind} from {sender}: {reason}");
    };
    let mut deliver_to_host = false;
    let result = match *target {
        RelayTarget::ToAll => {
            if !from_host {
                return refuse("ToAll is host-only");
            }
            context
                .server
                .as_mut()
                .map(|s| s.broadcast_message(message))
        }
        RelayTarget::ToHost => {
            deliver_to_host = true;
            None
        }
        RelayTarget::ToPeer(peer) => {
            if !from_host {
                return refuse("ToPeer is host-only");
            }
            if peer == host_id {
                deliver_to_host = true;
                None
            } else {
                let Some(server) = context.server.as_mut() else {
                    return;
                };
                if !server.client_ids_iter().any(|id| id == peer) {
                    return refuse("the peer it is for is not connected");
                }
                Some(server.send_message(peer, message))
            }
        }
        RelayTarget::ToOwnerOf(network_object_id) => {
            let owner = find_network_object(context.objects, context.scene, network_object_id)
                .map(|(_, owner_id)| owner_id)
                .or_else(|| {
                    context
                        .server
                        .as_ref()
                        .and_then(|s| s.record().owner(network_object_id))
                });
            match owner {
                Some(owner_id) if owner_id == acting_client_id => {}
                Some(owner_id) => {
                    return refuse(&format!(
                        "network object {network_object_id} belongs to {}",
                        context.player(owner_id)
                    ))
                }
                None => {
                    return refuse(&format!(
                        "network object {network_object_id} is not known to the host"
                    ))
                }
            }
            deliver_to_host = !from_host;
            context
                .server
                .as_mut()
                .map(|s| s.broadcast_message_except(acting_client_id, message))
        }
    };
    if let Some(Err(e)) = result {
        log::warn!("Failed to relay game message of type {kind}: {e}");
    }
    if deliver_to_host {
        context
            .inbox
            .push_message(acting_client_id, *kind, payload.clone());
    }
}

/// Message handler for game messages: the server checks and relays them, and
/// a client keeps the ones the server delivered for the game to read.
pub(crate) struct NetworkGameMessages;

impl MessageHandler<ReplicationContext<'_>> for NetworkGameMessages {
    fn handle_message(
        &mut self,
        context: &mut ReplicationContext,
        sender: MessageSender,
        message: &GameMessage,
    ) -> MessageHandlerResult {
        let GameMessage::Custom {
            from_client_id,
            kind,
            payload,
            ..
        } = message
        else {
            return MessageHandlerResult::Ignore;
        };
        if context.server.is_some() {
            relay_on_server(context, sender.acting_client(*from_client_id), message);
        } else if sender == MessageSender::Server {
            context
                .inbox
                .push_message(*from_client_id, *kind, payload.clone());
        } else {
            log::warn!("Ignored a game message not sent by the server");
        }
        MessageHandlerResult::Consume
    }
}

#[cfg(test)]
mod tests;
