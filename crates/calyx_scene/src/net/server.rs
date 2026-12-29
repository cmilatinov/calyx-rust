use crate::error::BoxedError;
use crate::net::ending::Ending;
use crate::net::link::{LinkState, LinkWatch};
use crate::net::message::{connection_config, GameChannel, GameMessage};
use crate::net::outgoing_syncs::{grouped, Sample};
#[cfg(feature = "steam")]
use crate::net::steam::SteamHost;
use crate::net::{
    Departure, MessageQueue, MessageRoute, MessageSender, NetworkIdRange, NetworkObjectId,
    ReplicationRecord, ServerEvent, SessionStamp, SnapshotPlan, SNAPSHOT_CHUNK_BYTES,
    SNAPSHOT_LIVE_HEADROOM_BYTES,
};
use crate::steam::{LobbyId, Steam};
use renet::{ClientId, RenetServer};
use renet_netcode::{NetcodeServerTransport, ServerAuthentication, ServerConfig};
use std::collections::{BTreeMap, HashMap};
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, SystemTime};

/// What carries the server's packets to its clients.
enum ServerTransport {
    Udp {
        transport: Box<NetcodeServerTransport>,
        addr: SocketAddr,
    },
    #[cfg(feature = "steam")]
    Steam(Box<SteamHost>),
}

impl ServerTransport {
    /// How long nothing came from a connected client.
    fn silence(&self, client_id: ClientId) -> Option<Duration> {
        match self {
            Self::Udp { transport, .. } => transport.time_since_last_received_packet(client_id),
            #[cfg(feature = "steam")]
            Self::Steam(host) => host.silence(client_id),
        }
    }

    /// How Steam rates the connection to a client, at this end and at the other.
    fn quality(&self, client_id: ClientId) -> Option<(f32, f32)> {
        match self {
            Self::Udp { .. } => {
                let _ = client_id;
                None
            }
            #[cfg(feature = "steam")]
            Self::Steam(host) => host.quality(client_id),
        }
    }

    /// Why a client that had been `silent` for so long is gone, which renet puts
    /// down to `reason`.
    fn ending(
        &mut self,
        client_id: ClientId,
        reason: renet::DisconnectReason,
        silent: Duration,
    ) -> Ending {
        match self {
            Self::Udp { .. } => {
                let _ = client_id;
                Ending::of_client(reason, silent)
            }
            #[cfg(feature = "steam")]
            Self::Steam(host) => host.ending(client_id, reason, silent),
        }
    }
}

/// A connected client, for the log.
#[derive(Default)]
struct Guest {
    /// How long it has been connected.
    here_for: Duration,
    /// How long nothing had come from it at the last look.
    silent: Duration,
    link: LinkWatch,
}

/// Local authoritative server plus its transport.
pub struct Server {
    pub(super) server: RenetServer,
    transport: ServerTransport,
    /// Component syncs received from clients, waiting for
    /// [`Server::relay_component_syncs`] to check their sender's ownership.
    pending_syncs: Vec<(ClientId, MessageRoute, Sample)>,
    /// Network object id range reserved for each peer that joined this
    /// session, the host included, and for one that came back the last one. A
    /// range stays reserved after its peer leaves, since its objects may outlive
    /// the connection.
    id_ranges: HashMap<ClientId, NetworkIdRange>,
    /// The ranges of peers that came back with the same id, from before.
    former_ranges: HashMap<NetworkIdRange, ClientId>,
    /// Next range [`Server::reserve_id_range`] hands out; 0 is never used.
    next_id_range: NetworkIdRange,
    /// Replicated state changed at runtime, sent to each client that joins.
    record: ReplicationRecord,
    /// Client id of the host peer, which is not one of the transport's
    /// clients; each client learns it in its `SelfConnected`.
    host_id: ClientId,
    /// The short number that the logs know this session by.
    session: u32,
    guests: HashMap<ClientId, Guest>,
    /// How many clients have come so far.
    arrivals: u32,
}

impl Server {
    /// Binds a server socket and starts listening on `socket_addr`, for the
    /// host peer `host_id`.
    pub fn new(socket_addr: SocketAddr, host_id: ClientId) -> Result<Self, BoxedError> {
        let socket = UdpSocket::bind(socket_addr).map_err(Box::new)?;
        let bound_addr = socket.local_addr().map_err(Box::new)?;

        #[cfg(debug_assertions)]
        log::warn!("Using unsecure server authentication (debug build)");

        let config = ServerConfig {
            current_time: SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap(),
            max_clients: 32,
            protocol_id: GameMessage::PROTOCOL_ID,
            public_addresses: vec![bound_addr],
            authentication: Self::authentication(),
        };
        let transport = NetcodeServerTransport::new(config, socket).map_err(Box::new)?;
        Ok(Self::with_transport(
            ServerTransport::Udp {
                transport: Box::new(transport),
                addr: bound_addr,
            },
            host_id,
        ))
    }

    /// Opens a friends-only Steam lobby for `max_players`, the host included,
    /// and listens for its members. The host peer's id is its Steam account's.
    #[cfg(feature = "steam")]
    pub(crate) fn over_steam(steam: &Steam, max_players: u32) -> Result<Self, BoxedError> {
        let host = SteamHost::new(steam, max_players)?;
        let host_id = host.host_id();
        Ok(Self::with_transport(
            ServerTransport::Steam(Box::new(host)),
            host_id,
        ))
    }

    #[cfg(not(feature = "steam"))]
    pub(crate) fn over_steam(_: &Steam, _: u32) -> Result<Self, BoxedError> {
        Err(Steam::UNAVAILABLE.into())
    }

    fn with_transport(transport: ServerTransport, host_id: ClientId) -> Self {
        Self {
            server: RenetServer::new(connection_config()),
            transport,
            pending_syncs: Vec::new(),
            id_ranges: HashMap::new(),
            former_ranges: HashMap::new(),
            next_id_range: 1,
            record: ReplicationRecord::default(),
            host_id,
            session: 1000 + rand::random::<u32>() % 9000,
            guests: HashMap::new(),
            arrivals: 0,
        }
    }

    /// Client id of the host peer.
    pub(crate) fn host_id(&self) -> ClientId {
        self.host_id
    }

    /// The short number that the logs know this session by.
    pub(crate) fn session(&self) -> u32 {
        self.session
    }

    /// What the log calls the peer `client_id`: by the number of its id range, as a
    /// Steam id does not belong into a log that players send around.
    pub(crate) fn player(&self, client_id: ClientId) -> String {
        player(self.id_range(client_id))
    }

    /// Writes into the log how far a client is with joining.
    pub(crate) fn log_join_step(&self, client_id: ClientId, step: &str) {
        let here_for = self.guests.get(&client_id).map(|guest| guest.here_for);
        log::info!(
            "{}, {:.2} s after its connection: {step}",
            self.player(client_id),
            here_for.unwrap_or_default().as_secs_f32()
        );
    }

    /// How the connection to a client is.
    pub(crate) fn link(&self, client_id: ClientId) -> Option<LinkState> {
        Some(self.guests.get(&client_id)?.link.state())
    }

    /// Looks at the connection of each client, `passed` seconds after the last time,
    /// and writes into the log what it has to know.
    pub(crate) fn watch(&mut self, passed: f32) {
        for (&client_id, guest) in &mut self.guests {
            let Ok(info) = self.server.network_info(client_id) else {
                continue;
            };
            let silent = self.transport.silence(client_id).unwrap_or_default();
            let state = LinkState {
                ping: info.rtt as f32,
                loss: info.packet_loss as f32,
                received: info.bytes_received_per_second as f32,
                sent: info.bytes_sent_per_second as f32,
                silent: silent.as_secs_f32(),
                quality: self.transport.quality(client_id),
            };
            if let Some(line) = guest.link.update(passed, state) {
                line.log(&player(self.id_ranges.get(&client_id).copied()));
            }
        }
    }

    /// The Steam lobby the server takes its clients from, once it is open.
    pub(crate) fn lobby(&self) -> Option<LobbyId> {
        match &self.transport {
            ServerTransport::Udp { .. } => None,
            #[cfg(feature = "steam")]
            ServerTransport::Steam(host) => host.lobby(),
        }
    }

    /// Whether Steam could not open the lobby, so no client can ever join.
    pub(crate) fn has_failed(&self) -> bool {
        match &self.transport {
            ServerTransport::Udp { .. } => false,
            #[cfg(feature = "steam")]
            ServerTransport::Steam(host) => host.has_failed(),
        }
    }

    /// In debug builds, use unsecure authentication for easy local testing.
    /// Release builds log a warning — replace with secure auth before shipping.
    fn authentication() -> ServerAuthentication {
        #[cfg(not(debug_assertions))]
        log::warn!(
            "ServerAuthentication::Unsecure used in release build — \
             replace with secure authentication before shipping"
        );
        ServerAuthentication::Unsecure
    }

    /// Advances the server, emits connection events, and queues any received
    /// client messages.
    ///
    /// A client that just connected gets its `SelfConnected` and its join
    /// snapshot here, as soon as the transport reports it and before this
    /// call queues, relays or sends anything else. Every live message reaches
    /// it later on the same ordered channel, so it never sees one before the
    /// snapshot, and the snapshot holds every change relayed before it.
    pub fn update(&mut self, queue: &mut MessageQueue, duration: Duration) {
        self.server.update(duration);
        for (&client_id, guest) in &mut self.guests {
            guest.here_for += duration;
            guest.silent = self.transport.silence(client_id).unwrap_or_default() + duration;
        }
        match &mut self.transport {
            ServerTransport::Udp { transport, .. } => {
                if let Err(err) = transport.update(duration, &mut self.server) {
                    log::error!("Error updating server transport: {err:?}");
                }
            }
            #[cfg(feature = "steam")]
            ServerTransport::Steam(host) => host.update(&mut self.server),
        }

        while let Some(event) = self.server.get_event() {
            let event = match event {
                renet::ServerEvent::ClientConnected { client_id } => {
                    self.guests.insert(client_id, Guest::default());
                    self.arrivals += 1;
                    self.welcome_client(client_id);
                    ServerEvent::ClientConnected { client_id }
                }
                renet::ServerEvent::ClientDisconnected { client_id, reason } => {
                    let why = self.part_with(client_id, reason);
                    ServerEvent::ClientDisconnected { client_id, why }
                }
            };
            queue.queue_message(MessageSender::Local, GameMessage::ServerEvent(event));
        }
        #[cfg(feature = "steam")]
        if let ServerTransport::Steam(host) = &mut self.transport {
            for client_id in host.take_lobby_leavers() {
                self.log_join_step(client_id, "Steam says that it is no longer in the lobby");
            }
        }

        let Self {
            server,
            transport,
            pending_syncs,
            id_ranges,
            ..
        } = self;
        for client_id in server.clients_id() {
            let sender = || player(id_ranges.get(&client_id).copied());
            for channel in GameChannel::ALL {
                while let Some(bytes) = server.receive_message(client_id, channel) {
                    let message = match bincode::serde::decode_from_slice::<GameMessage, _>(
                        &bytes,
                        bincode::config::standard(),
                    ) {
                        Ok((message, _)) => message,
                        Err(e) => {
                            log::error!("Failed to decode a message from {}: {e}", sender());
                            continue;
                        }
                    };
                    if let Err(reason) = message.check_client_origin(client_id) {
                        log::warn!("Rejected a message from {}: it {reason}", sender());
                        continue;
                    }
                    for message in message.split() {
                        if let GameMessage::SyncComponent {
                            time,
                            network_object_id,
                            component_uuid,
                            data,
                            ..
                        } = &message
                        {
                            let route = MessageRoute {
                                network_object_id: *network_object_id,
                                component_uuid: *component_uuid,
                            };
                            let sample = Sample {
                                time: *time,
                                data: data.clone(),
                            };
                            pending_syncs.push((client_id, route, sample));
                        }
                        queue.queue_message(MessageSender::Client(client_id), message);
                    }
                }
            }
        }

        match transport {
            ServerTransport::Udp { transport, .. } => transport.send_packets(server),
            #[cfg(feature = "steam")]
            ServerTransport::Steam(host) => host.send_packets(server),
        }
    }

    /// Writes into the log why a client is gone, and what its connection was like
    /// before if it was lost.
    fn part_with(&mut self, client_id: ClientId, reason: renet::DisconnectReason) -> Departure {
        let guest = self.guests.remove(&client_id).unwrap_or_default();
        let ending = self.transport.ending(client_id, reason, guest.silent);
        let player = self.player(client_id);
        let here_for = guest.here_for.as_secs();
        if ending.departure == Departure::Lost {
            log::warn!("{player} {ending}, after {here_for} s in the session");
            for second in guest.link.history(&player) {
                log::info!("{second}");
            }
        } else {
            log::info!("{player} {ending}, after {here_for} s in the session");
        }
        ending.departure
    }

    /// Sends a client that just connected its `SelfConnected`, then its join
    /// snapshot, and tells every other client it joined.
    fn welcome_client(&mut self, client_id: ClientId) {
        let Some(id_range) = self.reserve_id_range(client_id) else {
            log::error!("No network object id range left for a client");
            return;
        };
        self.log_join_step(client_id, &format!("it is in session {}", self.session));
        let clients = self.client_ids_iter();
        let clients = clients.filter_map(|id| Some((id, self.id_range(id)?)));
        let self_connected = GameMessage::SelfConnected {
            clients: clients.collect(),
            id_range,
            host_id: self.host_id,
            session: SessionStamp::now(self.session),
        };
        if let Err(e) = self.send_message(client_id, &self_connected) {
            log::warn!(
                "Failed to send SelfConnected to {}: {e}",
                self.player(client_id)
            );
        }
        self.send_join_snapshot(client_id);
        let connected = GameMessage::ClientConnected {
            client_id,
            id_range,
        };
        if let Err(e) = self.broadcast_message_except(client_id, &connected) {
            log::warn!("Failed to broadcast ClientConnected: {e}");
        }
    }

    /// Sends `client_id` the snapshot of the replicated state changed at
    /// runtime, on the reliable ordered channel.
    ///
    /// The snapshot is split into messages of up to [`SNAPSHOT_CHUNK_BYTES`].
    /// All of it must fit in the channel's free memory, less
    /// [`SNAPSHOT_LIVE_HEADROOM_BYTES`] for live traffic, or renet would
    /// disconnect the client. A larger snapshot is cut to its longest prefix
    /// that fits, with a warning that names its size.
    fn send_join_snapshot(&mut self, client_id: ClientId) {
        let messages = self.record.messages(SNAPSHOT_CHUNK_BYTES);
        if messages.is_empty() {
            self.log_join_step(client_id, "nothing changed yet, so it needs no snapshot");
            return;
        }
        let channel = GameChannel::ReliableOrdered;
        let budget = self
            .server
            .channel_available_memory(client_id, channel)
            .saturating_sub(SNAPSHOT_LIVE_HEADROOM_BYTES);
        let plan = SnapshotPlan::new(&messages, budget);
        if plan.is_truncated() {
            log::warn!(
                "Join snapshot for {} is {} bytes, over its {budget}-byte budget on the \
                 reliable channel; sending the first {} bytes, so the client misses the \
                 rest of the replicated state",
                self.player(client_id),
                plan.total_bytes,
                plan.sent_bytes
            );
        } else {
            let objects = messages.iter().map(GameMessage::spawned_objects);
            let step = format!(
                "sent the snapshot, {} objects and {:.1} kB in {} messages",
                objects.sum::<usize>(),
                plan.total_bytes as f32 / 1000.0,
                plan.messages.len()
            );
            self.log_join_step(client_id, &step);
        }
        for bytes in plan.messages {
            self.server.send_message(client_id, channel, bytes);
        }
    }

    /// Relays the component syncs received from clients since the last call
    /// to every client but their sender, and keeps each relayed payload as
    /// its component's latest for the join snapshot.
    ///
    /// `owner_of` returns the owner of a network object the host holds. A
    /// sync for an object its sender does not own is dropped. The host may not
    /// hold every object; a sync for an object it does not hold is checked
    /// against the owner the record keeps, and one for an object neither
    /// knows is relayed without being kept, so each receiving peer checks
    /// ownership itself.
    pub fn relay_component_syncs(
        &mut self,
        mut owner_of: impl FnMut(NetworkObjectId) -> Option<ClientId>,
    ) {
        let mut accepted: BTreeMap<ClientId, Vec<_>> = BTreeMap::new();
        for (sender, route, sample) in std::mem::take(&mut self.pending_syncs) {
            let id = route.network_object_id;
            let owner = owner_of(id).or_else(|| self.record.owner(id));
            match owner {
                Some(owner_id) if owner_id != sender => {
                    log::warn!(
                        "Rejected sync of network object {id} of {} from {}",
                        self.player(owner_id),
                        self.player(sender)
                    );
                    continue;
                }
                Some(_) => self
                    .record
                    .component_sync(id, route.component_uuid, &sample.data),
                None => {}
            }
            accepted.entry(sender).or_default().push((route, sample));
        }
        for (sender, samples) in accepted {
            for message in grouped(sender, samples) {
                if let Err(e) = self.broadcast_message_except(sender, &message) {
                    log::warn!("Failed to pass on syncs: {e}");
                }
            }
        }
    }

    /// The replicated state the server accepted at runtime, which it sends
    /// each client that joins.
    pub fn record(&self) -> &ReplicationRecord {
        &self.record
    }

    /// Mutable access to [`Server::record`], for the handlers that accept
    /// replicated changes and the host's own changes.
    pub(crate) fn record_mut(&mut self) -> &mut ReplicationRecord {
        &mut self.record
    }

    /// Reserves the next unused network object id range for `client_id`, which
    /// has just joined. Returns `None` once every range is used up.
    ///
    /// Over Steam a peer that comes back has the same id as before. It gets
    /// another range all the same: it counts from the start of it, and what it
    /// spawned before may still be there.
    pub fn reserve_id_range(&mut self, client_id: ClientId) -> Option<NetworkIdRange> {
        let range = self.next_id_range;
        self.next_id_range = range.checked_add(1)?;
        if let Some(former) = self.id_ranges.insert(client_id, range) {
            self.former_ranges.insert(former, client_id);
        }
        Some(range)
    }

    /// The peer that had `range` before it left and came back, if one did.
    pub(crate) fn former_range_of(&self, range: NetworkIdRange) -> Option<ClientId> {
        self.former_ranges.get(&range).copied()
    }

    /// Returns the network object id range reserved for `client_id`, if any.
    pub fn id_range(&self, client_id: ClientId) -> Option<NetworkIdRange> {
        self.id_ranges.get(&client_id).copied()
    }

    /// Drops the component syncs no [`Server::relay_component_syncs`] call
    /// relayed.
    pub(crate) fn discard_component_syncs(&mut self) {
        self.pending_syncs.clear();
    }

    /// Serializes one protocol message into bytes suitable for Renet.
    fn serialize_message(message: &GameMessage) -> Result<Vec<u8>, BoxedError> {
        Ok(
            bincode::serde::encode_to_vec(message, bincode::config::standard())
                .map_err(Box::new)?,
        )
    }

    /// Broadcasts `message` to every connected client.
    pub fn broadcast_message(&mut self, message: &GameMessage) -> Result<(), BoxedError> {
        let bytes = Self::serialize_message(message)?;
        self.server.broadcast_message(message.channel(), bytes);
        Ok(())
    }

    /// Broadcasts `message` to every client except `except_id`.
    pub fn broadcast_message_except(
        &mut self,
        except_id: ClientId,
        message: &GameMessage,
    ) -> Result<(), BoxedError> {
        let bytes = Self::serialize_message(message)?;
        self.server
            .broadcast_message_except(except_id, message.channel(), bytes);
        Ok(())
    }

    /// Sends `message` to one client.
    pub fn send_message(
        &mut self,
        client_id: ClientId,
        message: &GameMessage,
    ) -> Result<(), BoxedError> {
        let bytes = Self::serialize_message(message)?;
        self.server
            .send_message(client_id, message.channel(), bytes);
        Ok(())
    }

    /// How many clients have come so far.
    pub(crate) fn arrivals(&self) -> u32 {
        self.arrivals
    }

    /// Returns a snapshot of all connected client IDs.
    pub fn client_ids(&self) -> Vec<ClientId> {
        self.server.clients_id()
    }

    /// Iterates connected client IDs without allocating a vector.
    pub fn client_ids_iter<'a>(&'a self) -> impl Iterator<Item = ClientId> + 'a {
        self.server.clients_id_iter()
    }

    /// Returns the public addresses reported by the netcode transport, none
    /// in a Steam session.
    pub fn addresses(&self) -> Vec<SocketAddr> {
        match &self.transport {
            ServerTransport::Udp { transport, .. } => transport.addresses(),
            #[cfg(feature = "steam")]
            ServerTransport::Steam(_) => Vec::new(),
        }
    }

    /// Returns the bound local socket address, or `None` in a Steam session.
    pub(crate) fn udp_addr(&self) -> Option<SocketAddr> {
        match &self.transport {
            ServerTransport::Udp { addr, .. } => Some(*addr),
            #[cfg(feature = "steam")]
            ServerTransport::Steam(_) => None,
        }
    }

    /// Returns the bound local socket address.
    ///
    /// # Panics
    /// In a Steam session, whose server only
    /// [`Network`](crate::net::Network) can make.
    pub fn bound_addr(&self) -> SocketAddr {
        self.udp_addr().expect("a Steam session has no address")
    }
}

impl Drop for Server {
    /// Tells every client the session is over, so each one reports
    /// [`NetEvent::Disconnected`](crate::net::NetEvent::Disconnected) at once
    /// instead of when its connection times out.
    fn drop(&mut self) {
        match &mut self.transport {
            ServerTransport::Udp { transport, .. } => transport.disconnect_all(&mut self.server),
            #[cfg(feature = "steam")]
            ServerTransport::Steam(host) => host.disconnect_all(&mut self.server),
        }
    }
}

/// What the log calls the player whose network object ids are from `id_range`.
pub(crate) fn player(id_range: Option<NetworkIdRange>) -> String {
    match id_range {
        Some(number) => format!("Player {number}"),
        None => "An unknown player".into(),
    }
}
