use crate::core::AbsoluteTime;
use crate::math::Transform;
use crate::net::ids::network_object_id;
use crate::net::{Departure, NetworkIdRange, NetworkObjectId, RelayTarget, SnapshotEntry};
use renet::{ClientId, ConnectionConfig, DefaultChannel};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use uuid::Uuid;

/// Logical Renet channels used by the engine's multiplayer protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameChannel {
    /// Unreliable channel for time-sensitive state that can be dropped.
    Unreliable,
    /// Reliable channel with no ordering guarantee between messages.
    ReliableUnordered,
    /// Reliable ordered channel for gameplay and lifecycle events.
    ReliableOrdered,
}

impl GameChannel {
    /// All protocol channels in the order polled by client and server updates.
    pub const ALL: [Self; 3] = [
        Self::Unreliable,
        Self::ReliableUnordered,
        Self::ReliableOrdered,
    ];
}

/// How renet runs the connections. The reliable channels come first: a tick carries only
/// so many bytes, and what may get lost must not hold up what may not.
pub(crate) fn connection_config() -> ConnectionConfig {
    let mut channels = DefaultChannel::config();
    channels.reverse();
    ConnectionConfig {
        server_channels_config: channels.clone(),
        client_channels_config: channels,
        ..ConnectionConfig::default()
    }
}

impl From<GameChannel> for u8 {
    fn from(channel: GameChannel) -> Self {
        match channel {
            GameChannel::Unreliable => DefaultChannel::Unreliable.into(),
            GameChannel::ReliableUnordered => DefaultChannel::ReliableUnordered.into(),
            GameChannel::ReliableOrdered => DefaultChannel::ReliableOrdered.into(),
        }
    }
}

/// Connection lifecycle events emitted by the server and fed back through the
/// engine message queue.
#[derive(Debug, Serialize, Deserialize)]
pub enum ServerEvent {
    /// A client joined the session.
    ClientConnected { client_id: ClientId },
    /// A client left the session or was lost.
    ClientDisconnected { client_id: ClientId, why: Departure },
}

/// What the logs of two peers in a session are put together by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionStamp {
    /// A short number that the host made up.
    pub number: u32,
    /// What the clock in the host's log reads, in milliseconds since 1970 in the
    /// host's own time zone.
    pub clock: i64,
}

impl SessionStamp {
    /// Session `number`, now.
    pub fn now(number: u32) -> Self {
        let clock = chrono::Local::now().naive_local().and_utc();
        Self {
            number,
            clock: clock.timestamp_millis(),
        }
    }

    /// The host's clock as its log writes it.
    pub fn clock(&self) -> String {
        chrono::DateTime::from_timestamp_millis(self.clock)
            .map(|clock| clock.format("%Y-%m-%d %H:%M:%S%.3f").to_string())
            .unwrap_or_default()
    }
}

/// Messages exchanged between clients and the server.
#[derive(Debug, Serialize, Deserialize)]
pub enum GameMessage {
    // SERVER EVENTS
    /// Wrapped server lifecycle event.
    ServerEvent(ServerEvent),
    // CLIENT EVENTS
    /// Sent to a newly connected client with the clients in the session and the
    /// range of each, the range it allocates network object ids from, and which
    /// session it is.
    SelfConnected {
        clients: Vec<(ClientId, NetworkIdRange)>,
        id_range: NetworkIdRange,
        host_id: ClientId,
        session: SessionStamp,
    },
    /// Broadcast when a new peer joins.
    ClientConnected {
        client_id: ClientId,
        id_range: NetworkIdRange,
    },
    /// Broadcast when a peer disconnects.
    ClientDisconnected { client_id: ClientId, why: Departure },
    // SYNCHRONIZATION EVENTS
    /// Periodic host-to-client clock synchronization message.
    SyncTime { current_time: AbsoluteTime },
    /// Replicated component state for one network object, and what its owner's
    /// own clock read then.
    SyncComponent {
        time: AbsoluteTime,
        network_object_id: NetworkObjectId,
        from_client_id: ClientId,
        component_uuid: Uuid,
        data: Vec<u8>,
    },
    /// What `SyncComponent` says of one object, for many at once. They have the same
    /// component, their ids are in the same range, and their owner's clock read the
    /// same. Whoever gets it [splits](Self::split) it up.
    SyncGroup {
        time: AbsoluteTime,
        from_client_id: ClientId,
        component_uuid: Uuid,
        id_range: NetworkIdRange,
        /// The last half of each object's id, and the component's data.
        values: Vec<(u32, Vec<u8>)>,
    },
    /// Ownership transfer for a replicated object.
    TransferOwnership {
        network_object_id: NetworkObjectId,
        from_client_id: ClientId,
        to_client_id: ClientId,
    },
    /// Prefab spawn request or replication event.
    SpawnPrefab {
        network_object_ids: HashMap<u32, NetworkObjectId>,
        from_client_id: ClientId,
        prefab_id: Uuid,
        /// Where the instance's root stands, if not where the prefab has it.
        place: Option<Transform>,
    },
    /// Request to destroy a replicated object.
    DestroyGameObject {
        network_object_id: NetworkObjectId,
        from_client_id: ClientId,
    },
    /// Enables or disables one component of a replicated object.
    SetComponentEnabled {
        network_object_id: NetworkObjectId,
        from_client_id: ClientId,
        component_uuid: Uuid,
        enabled: bool,
    },
    // JOIN SNAPSHOT
    /// Part of the snapshot the server sends a client that joins, right
    /// after its `SelfConnected`: replicated state changed at runtime, applied
    /// in order. See [`crate::net::ReplicationRecord`].
    JoinSnapshot { entries: Vec<SnapshotEntry> },
    /// Latest synced payload of one synchronized component, sent to a joining
    /// client after the last `JoinSnapshot` chunk.
    SnapshotComponent {
        network_object_id: NetworkObjectId,
        component_uuid: Uuid,
        data: Vec<u8>,
    },
    // GAME MESSAGES
    /// One game [`NetMessage`](crate::net::NetMessage) value: its type's UUID,
    /// the route the server checks, and its bincode payload.
    Custom {
        from_client_id: ClientId,
        target: RelayTarget,
        channel: GameChannel,
        kind: Uuid,
        payload: Vec<u8>,
    },
}

impl GameMessage {
    const PROTOCOL_SCHEMA: &str = concat!(
        "ServerEvent{ClientConnected(client_id:ClientId),",
        "ClientDisconnected(client_id:ClientId,why:Departure)};",
        "GameMessage{ServerEvent(ServerEvent),",
        "SelfConnected(clients:Vec<(ClientId,NetworkIdRange)>,id_range:NetworkIdRange,",
        "host_id:ClientId,session:SessionStamp(number:u32,clock:i64)),",
        "ClientConnected(client_id:ClientId,id_range:NetworkIdRange),",
        "ClientDisconnected(client_id:ClientId,why:Departure),",
        "SyncTime(current_time:AbsoluteTime),",
        "SyncComponent(time:AbsoluteTime,network_object_id:NetworkObjectId,",
        "from_client_id:ClientId,component_uuid:Uuid,data:Vec<u8>),",
        "SyncGroup(time:AbsoluteTime,from_client_id:ClientId,component_uuid:Uuid,",
        "id_range:NetworkIdRange,values:Vec<(u32,Vec<u8>)>),",
        "TransferOwnership(network_object_id:NetworkObjectId,",
        "from_client_id:ClientId,to_client_id:ClientId),",
        "SpawnPrefab(network_object_ids:HashMap<u32,NetworkObjectId>,",
        "from_client_id:ClientId,prefab_id:Uuid,place:Option<Transform>),",
        "DestroyGameObject(network_object_id:NetworkObjectId,from_client_id:ClientId),",
        "SetComponentEnabled(network_object_id:NetworkObjectId,from_client_id:ClientId,",
        "component_uuid:Uuid,enabled:bool),",
        "JoinSnapshot(entries:Vec<SnapshotEntry>),",
        "SnapshotComponent(network_object_id:NetworkObjectId,component_uuid:Uuid,data:Vec<u8>),",
        "Custom(from_client_id:ClientId,target:RelayTarget,channel:GameChannel,kind:Uuid,",
        "payload:Vec<u8>)};",
        "Departure{Left,Lost,Refused};",
        "GameChannel{Unreliable,ReliableUnordered,ReliableOrdered};",
        "RelayTarget{ToAll,ToHost,ToPeer(ClientId),ToOwnerOf(NetworkObjectId)};",
        "SnapshotEntry{Destroy(network_object_id:NetworkObjectId),",
        "Spawn(prefab_id:Uuid,network_object_ids:HashMap<u32,NetworkObjectId>,owner_id:ClientId,",
        "place:Option<Transform>),",
        "Owner(network_object_id:NetworkObjectId,owner_id:ClientId),",
        "ComponentEnabled(network_object_id:NetworkObjectId,component_uuid:Uuid,enabled:bool)}",
    );

    /// Stable FNV-1a hash of the protocol schema string.
    ///
    /// Both client and server use this to reject incompatible builds.
    pub const PROTOCOL_ID: u64 = fnv1a64(Self::PROTOCOL_SCHEMA.as_bytes());

    /// Returns the client the message claims to come from, for the variants
    /// that carry one.
    pub fn claimed_sender(&self) -> Option<ClientId> {
        match self {
            Self::SyncComponent { from_client_id, .. }
            | Self::SyncGroup { from_client_id, .. }
            | Self::TransferOwnership { from_client_id, .. }
            | Self::SpawnPrefab { from_client_id, .. }
            | Self::DestroyGameObject { from_client_id, .. }
            | Self::SetComponentEnabled { from_client_id, .. }
            | Self::Custom { from_client_id, .. } => Some(*from_client_id),
            Self::ServerEvent(_)
            | Self::SelfConnected { .. }
            | Self::ClientConnected { .. }
            | Self::ClientDisconnected { .. }
            | Self::SyncTime { .. }
            | Self::JoinSnapshot { .. }
            | Self::SnapshotComponent { .. } => None,
        }
    }

    /// Checks a message the server received from client `sender` over the
    /// transport.
    ///
    /// A client may only send messages that carry a sender id, and that id
    /// must be its own transport id. Anything else is spoofed or not meant
    /// for the server.
    pub fn check_client_origin(&self, sender: ClientId) -> Result<(), String> {
        match self.claimed_sender() {
            Some(claimed) if claimed == sender => Ok(()),
            Some(claimed) => Err(format!(
                "claims sender {claimed} but the transport reports {sender}"
            )),
            None => Err(String::from("is a server-only message")),
        }
    }

    /// The messages to handle in place of this one: those of a group, or only itself.
    pub(crate) fn split(self) -> Vec<Self> {
        let Self::SyncGroup {
            time,
            from_client_id,
            component_uuid,
            id_range,
            values,
        } = self
        else {
            return vec![self];
        };
        let split = values.into_iter().map(|(number, data)| {
            let network_object_id = network_object_id(id_range, number);
            Self::SyncComponent {
                time,
                network_object_id,
                from_client_id,
                component_uuid,
                data,
            }
        });
        split.collect()
    }

    /// How many network objects a part of a join snapshot brings.
    pub(crate) fn spawned_objects(&self) -> usize {
        let Self::JoinSnapshot { entries } = self else {
            return 0;
        };
        let objects = entries.iter().map(|entry| match entry {
            SnapshotEntry::Spawn {
                network_object_ids, ..
            } => network_object_ids.len(),
            _ => 0,
        });
        objects.sum()
    }

    /// Returns the transport channel to use for this message type.
    pub fn channel(&self) -> GameChannel {
        match self {
            Self::SyncTime { .. } | Self::SyncComponent { .. } | Self::SyncGroup { .. } => {
                GameChannel::Unreliable
            }
            // `SelfConnected` shares the ordered channel with the join
            // snapshot and live lifecycle messages, so a client always knows
            // its id before it applies any of them.
            Self::ServerEvent(_)
            | Self::SelfConnected { .. }
            | Self::JoinSnapshot { .. }
            | Self::SnapshotComponent { .. }
            | Self::ClientConnected { .. }
            | Self::ClientDisconnected { .. }
            | Self::TransferOwnership { .. }
            | Self::SpawnPrefab { .. }
            | Self::DestroyGameObject { .. }
            | Self::SetComponentEnabled { .. } => GameChannel::ReliableOrdered,
            Self::Custom { channel, .. } => *channel,
        }
    }
}

const fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325;
    let mut index = 0;
    while index < bytes.len() {
        hash ^= bytes[index] as u64;
        hash = hash.wrapping_mul(0x100000001b3);
        index += 1;
    }
    hash
}

/// Peer that delivered a queued message, as the transport reported it.
///
/// This is the authority for who sent a message: unlike a sender id inside
/// the message, a client cannot choose it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageSender {
    /// Produced by this process, such as a server lifecycle event.
    Local,
    /// Received by the local client from the server.
    Server,
    /// Received by the local server from the client with this transport id.
    Client(ClientId),
}

impl MessageSender {
    /// Returns the client a message acts for.
    ///
    /// A message the server received from a client acts for that client's
    /// transport id, whatever id it claims. Messages relayed by the server
    /// or produced locally act for `claimed`, which the server checked on
    /// intake.
    pub fn acting_client(self, claimed: ClientId) -> ClientId {
        match self {
            Self::Client(client_id) => client_id,
            Self::Local | Self::Server => claimed,
        }
    }
}

/// Destination of a message meant for one synchronized component of one
/// network object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MessageRoute {
    /// Network object the message targets.
    pub network_object_id: NetworkObjectId,
    /// Synchronized component of that object the message targets.
    pub component_uuid: Uuid,
}

impl GameMessage {
    /// Returns the route of a message meant for one synchronized component,
    /// or `None` for a message any handler may consume.
    pub fn route(&self) -> Option<MessageRoute> {
        match self {
            Self::SyncComponent {
                network_object_id,
                component_uuid,
                ..
            }
            | Self::SnapshotComponent {
                network_object_id,
                component_uuid,
                ..
            } => Some(MessageRoute {
                network_object_id: *network_object_id,
                component_uuid: *component_uuid,
            }),
            _ => None,
        }
    }
}

/// Queued message with the peer that delivered it.
type QueuedMessage = (MessageSender, GameMessage);

/// FIFO queues of decoded network messages waiting to be handled by engine
/// systems, each message stamped with the peer that delivered it.
///
/// Messages wait in one bucket per [`GameMessage::route`]: the `None`
/// bucket is shared by system-level handlers, and each `Some(route)` bucket
/// holds one synchronized component's messages, so a component reads only
/// its own through [`MessageQueue::receive_messages`].
#[derive(Debug, Default)]
pub struct MessageQueue {
    messages: HashMap<Option<MessageRoute>, VecDeque<QueuedMessage>>,
}

/// Callback interface used to consume queued network messages, given a
/// context `C` of the state the handler reads and changes.
pub trait MessageHandler<C> {
    /// Handles `message`, delivered by `sender`.
    fn handle_message(
        &mut self,
        context: &mut C,
        sender: MessageSender,
        message: &GameMessage,
    ) -> MessageHandlerResult;
}

/// Outcome of handling one queued message.
pub enum MessageHandlerResult {
    /// Message was handled and should be removed from the queue.
    Consume,
    /// Message was not handled and should remain queued for another handler
    /// until the end of the tick.
    Ignore,
}

impl MessageQueue {
    /// Appends a decoded message delivered by `sender` to the bucket of its
    /// route.
    pub fn queue_message(&mut self, sender: MessageSender, message: GameMessage) {
        self.messages
            .entry(message.route())
            .or_default()
            .push_back((sender, message));
    }

    /// Number of queued messages across all buckets.
    pub fn len(&self) -> usize {
        self.messages.values().map(VecDeque::len).sum()
    }

    /// Returns whether no message is queued.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Dispatches the messages queued for `route` to `handler`; `None` is the
    /// bucket of messages that have no route.
    ///
    /// Messages that return [`MessageHandlerResult::Consume`] are removed.
    /// Messages that return [`MessageHandlerResult::Ignore`] stay queued for a
    /// later pass until [`MessageQueue::expire`] drops them.
    pub fn receive_messages<C, H: MessageHandler<C>>(
        &mut self,
        route: Option<MessageRoute>,
        context: &mut C,
        handler: &mut H,
    ) {
        let Some(messages) = self.messages.get_mut(&route) else {
            return;
        };
        messages.retain(|(sender, msg)| {
            matches!(
                handler.handle_message(context, *sender, msg),
                MessageHandlerResult::Ignore
            )
        });
        if messages.is_empty() {
            self.messages.remove(&route);
        }
    }

    /// Drops every queued message and returns how many were dropped.
    ///
    /// Call this once every handler has had its pass, so messages no handler
    /// consumes do not pile up.
    pub fn expire(&mut self) -> usize {
        let expired = self.len();
        self.messages.clear();
        expired
    }
}
