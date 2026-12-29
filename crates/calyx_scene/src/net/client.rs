use crate::error::BoxedError;
use crate::net::ending::Ending;
use crate::net::link::{LinkState, LinkWatch};
use crate::net::message::{connection_config, GameChannel, GameMessage};
use crate::net::server::player;
#[cfg(feature = "steam")]
use crate::net::steam::SteamGuest;
use crate::net::{MessageQueue, MessageSender, NetworkIdAllocator, NetworkIdRange, SessionStamp};
use crate::steam::{LobbyId, Steam};
use renet::{ClientId, DisconnectReason, RenetClient};
use renet_netcode::{ClientAuthentication, NetcodeClientTransport, NetcodeDisconnectReason};
use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::time::{Duration, SystemTime};

/// What a client's log calls the host.
pub(crate) const THE_HOST: &str = "The host";

/// The host reserves its id range first.
const HOST_ID_RANGE: NetworkIdRange = 1;

/// What carries a client's packets to the host.
enum ClientTransport {
    Udp(Box<NetcodeClientTransport>),
    #[cfg(feature = "steam")]
    Steam(Box<SteamGuest>),
}

/// Local Renet client plus its transport, once it connects to a host.
pub struct Client {
    client: RenetClient,
    transport: Option<ClientTransport>,
    pub(crate) client_ids: Vec<ClientId>,
    /// Allocates the local peer's network object ids from the range the
    /// server assigned it.
    pub(crate) network_ids: NetworkIdAllocator,
    /// The id range of every peer this one heard of, by which the log names it.
    id_ranges: HashMap<ClientId, NetworkIdRange>,
    /// The number of the session, once the client is in it.
    session: Option<u32>,
    /// How many other clients have come since then.
    arrivals: u32,
    /// Time since it began to connect.
    joining_for: Duration,
    /// Whether the log knows that the connection is open.
    was_open: bool,
    link: LinkWatch,
    /// Why the connection is over.
    ending: Option<Ending>,
}

impl Default for Client {
    fn default() -> Self {
        Self {
            client: RenetClient::new(connection_config()),
            transport: None,
            client_ids: Default::default(),
            network_ids: Default::default(),
            id_ranges: HashMap::new(),
            session: None,
            arrivals: 0,
            joining_for: Duration::ZERO,
            was_open: false,
            link: LinkWatch::default(),
            ending: None,
        }
    }
}

impl Client {
    /// Creates a disconnected client instance.
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn generate_client_id() -> ClientId {
        loop {
            let client_id = rand::random::<ClientId>();
            if client_id != 0 {
                return client_id;
            }
        }
    }

    /// The address a client connecting to `server_addr` binds: the
    /// unspecified address of the server address's family, so every
    /// interface, with a port the OS chooses.
    pub(crate) fn bind_addr(server_addr: SocketAddr) -> SocketAddr {
        match server_addr {
            SocketAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
            SocketAddr::V6(_) => (Ipv6Addr::UNSPECIFIED, 0).into(),
        }
    }

    /// Connects the client to `server_addr` using the engine's netcode protocol.
    ///
    /// The socket binds on every interface ([`Client::bind_addr`]), so the
    /// host can be on this machine or on another one.
    pub fn connect(&mut self, server_addr: SocketAddr) -> Result<(), BoxedError> {
        self.connect_as(server_addr, Self::generate_client_id())
    }

    /// As [`Self::connect`], with the id `client_id`.
    pub(crate) fn connect_as(
        &mut self,
        server_addr: SocketAddr,
        client_id: ClientId,
    ) -> Result<(), BoxedError> {
        // One that fails leaves the session as it is that this peer may be in.
        let transport = Self::transport_to(server_addr, client_id)?;
        *self = Self::default();
        self.transport = Some(ClientTransport::Udp(Box::new(transport)));
        // Not where, as the address may be a friend's home.
        log::info!("Joining, 0.00 s: looking for a host at an address");
        Ok(())
    }

    fn transport_to(
        server_addr: SocketAddr,
        client_id: ClientId,
    ) -> Result<NetcodeClientTransport, BoxedError> {
        let socket = UdpSocket::bind(Self::bind_addr(server_addr)).map_err(|e| {
            log::error!("Failed to bind socket: {e}");
            Box::new(e) as Box<dyn std::error::Error + Send + Sync>
        })?;

        let current_time = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_err(|e| {
                log::error!("System time error: {e}");
                Box::new(e) as Box<dyn std::error::Error + Send + Sync>
            })?;

        let authentication = ClientAuthentication::Unsecure {
            server_addr,
            client_id,
            user_data: None,
            protocol_id: GameMessage::PROTOCOL_ID,
        };

        NetcodeClientTransport::new(current_time, authentication, socket).map_err(|e| {
            log::error!("Failed to create transport: {e}");
            Box::new(e) as Box<dyn std::error::Error + Send + Sync>
        })
    }

    /// Enters `lobby` and connects to its host over the following
    /// [`Client::update`] calls.
    #[cfg(feature = "steam")]
    pub(crate) fn connect_steam(
        &mut self,
        steam: &mut Steam,
        lobby: LobbyId,
    ) -> Result<(), BoxedError> {
        self.transport = Some(ClientTransport::Steam(Box::new(SteamGuest::new(
            steam, lobby,
        )?)));
        log::info!("Joining, 0.00 s: asked Steam to enter the friend's lobby");
        Ok(())
    }

    #[cfg(not(feature = "steam"))]
    pub(crate) fn connect_steam(&mut self, _: &mut Steam, _: LobbyId) -> Result<(), BoxedError> {
        Err(Steam::UNAVAILABLE.into())
    }

    /// The Steam lobby this client is in.
    pub(crate) fn lobby(&self) -> Option<LobbyId> {
        match self.transport.as_ref()? {
            ClientTransport::Udp(_) => None,
            #[cfg(feature = "steam")]
            ClientTransport::Steam(guest) => guest.lobby(),
        }
    }

    /// Advances the client and queues any received messages.
    pub fn update(&mut self, queue: &mut MessageQueue, duration: Duration) {
        if self.ending.is_some() {
            return;
        }
        self.joining_for += duration;
        let silent = self.silence() + duration;
        let Self {
            client,
            transport,
            ending,
            ..
        } = self;

        client.update(duration);

        // Only a guest over Steam has any.
        #[cfg_attr(not(feature = "steam"), allow(unused_mut))]
        let mut steps: Vec<String> = Vec::new();
        match transport {
            Some(ClientTransport::Udp(transport)) => {
                // Without a connection both fail, and the ending says why.
                let updated = transport.update(duration, client);
                if client.is_disconnected() {
                    *ending = Some(match transport.disconnect_reason() {
                        None | Some(NetcodeDisconnectReason::DisconnectedByClient) => {
                            let reason = client.disconnect_reason();
                            Ending::broken(reason.unwrap_or(DisconnectReason::Transport))
                        }
                        Some(reason) => Ending::of_host(reason, silent),
                    });
                } else {
                    if let Err(err) = updated {
                        log::error!("Error updating transport: {err}");
                    }
                    if transport.disconnect_reason().is_none() {
                        if let Err(err) = transport.send_packets(client) {
                            log::error!("Error sending packets: {err}");
                        }
                    }
                }
            }
            #[cfg(feature = "steam")]
            Some(ClientTransport::Steam(guest)) => {
                guest.update(duration, client);
                steps.append(&mut guest.take_steps());
                *ending = guest.take_ending();
            }
            None => {}
        }
        let is_open = client.is_connected();
        for step in steps {
            self.log_join_step(&step);
        }
        self.receive_messages(queue, is_open);
    }

    /// Queues what came from the server. That may be before renet says that the
    /// connection `is_open`.
    fn receive_messages(&mut self, queue: &mut MessageQueue, mut is_open: bool) {
        let client = &mut self.client;
        let (mut messages, mut objects, mut size) = (0, 0, 0);
        for channel in GameChannel::ALL {
            while let Some((message, bytes)) = client.receive_message(channel).and_then(|bytes| {
                bincode::serde::decode_from_slice::<GameMessage, _>(
                    &bytes,
                    bincode::config::standard(),
                )
                .map_err(|e| {
                    log::error!("Failed to decode message from server: {e}");
                    e
                })
                .ok()
            }) {
                if let GameMessage::JoinSnapshot { .. } | GameMessage::SnapshotComponent { .. } =
                    &message
                {
                    messages += 1;
                    objects += message.spawned_objects();
                    size += bytes;
                }
                is_open = true;
                for message in message.split() {
                    queue.queue_message(MessageSender::Server, message);
                }
            }
        }
        if is_open && !std::mem::replace(&mut self.was_open, true) {
            self.log_join_step("the connection to the host is open");
        }
        if messages > 0 {
            let size = size as f32 / 1000.0;
            self.log_join_step(&format!(
                "got {objects} objects and {size:.1} kB of the snapshot in {messages} messages"
            ));
        }
    }

    /// How long nothing came from the host.
    fn silence(&self) -> Duration {
        match &self.transport {
            Some(ClientTransport::Udp(transport)) => transport.time_since_last_received_packet(),
            #[cfg(feature = "steam")]
            Some(ClientTransport::Steam(guest)) => guest.silence(),
            None => Duration::ZERO,
        }
    }

    /// Takes in what the server says to a client that is now in its session: the
    /// range of its ids, and the other `clients` with theirs.
    pub(crate) fn enter(
        &mut self,
        id_range: NetworkIdRange,
        host_id: ClientId,
        clients: &[(ClientId, NetworkIdRange)],
        session: SessionStamp,
    ) {
        self.network_ids.assign(id_range);
        self.id_ranges = clients.iter().copied().collect();
        self.id_ranges.insert(host_id, HOST_ID_RANGE);
        let own = self.client_id();
        let others = clients.iter().map(|&(id, _)| id);
        self.client_ids = others.filter(|&id| own != Some(id)).collect();
        self.session = Some(session.number);
        self.log_join_step(&format!(
            "in session {} as {}, and the host's clock reads {}",
            session.number,
            player(Some(id_range)),
            session.clock()
        ));
    }

    /// Another client is in the session.
    pub(crate) fn meet(&mut self, client_id: ClientId, id_range: NetworkIdRange) {
        self.client_ids.push(client_id);
        self.id_ranges.insert(client_id, id_range);
        self.arrivals += 1;
    }

    /// What the log calls the peer `client_id`. See `Server::player`.
    pub(crate) fn player(&self, client_id: ClientId) -> String {
        player(self.id_range(client_id))
    }

    /// The range that the ids of the peer `client_id` are from, if it is known.
    pub(crate) fn id_range(&self, client_id: ClientId) -> Option<NetworkIdRange> {
        self.id_ranges.get(&client_id).copied()
    }

    /// How many other clients have come since this one is in the session.
    pub(crate) fn arrivals(&self) -> u32 {
        self.arrivals
    }

    /// The number of the session, once the client is in it.
    pub(crate) fn session(&self) -> Option<u32> {
        self.session
    }

    /// Writes into the log how far this client is with joining.
    pub(crate) fn log_join_step(&self, step: &str) {
        log::info!("Joining, {:.2} s: {step}", self.joining_for.as_secs_f32());
    }

    /// Why the connection is over, once it is.
    pub(crate) fn ending(&self) -> Option<&Ending> {
        self.ending.as_ref()
    }

    /// How the connection to the host is.
    pub(crate) fn link(&self) -> LinkState {
        self.link.state()
    }

    /// What the connection was like in the last seconds, for the log.
    pub(crate) fn link_history(&self) -> Vec<String> {
        self.link.history(THE_HOST)
    }

    /// Looks at the connection, `passed` seconds after the last time, and writes
    /// into the log what it has to know.
    pub(crate) fn watch(&mut self, passed: f32) {
        if self.ending.is_some() || !self.client.is_connected() {
            return;
        }
        let info = self.client.network_info();
        let state = LinkState {
            ping: info.rtt as f32,
            loss: info.packet_loss as f32,
            received: info.bytes_received_per_second as f32,
            sent: info.bytes_sent_per_second as f32,
            silent: self.silence().as_secs_f32(),
            quality: match &self.transport {
                #[cfg(feature = "steam")]
                Some(ClientTransport::Steam(guest)) => guest.quality(),
                _ => None,
            },
        };
        if let Some(line) = self.link.update(passed, state) {
            line.log(THE_HOST);
        }
    }

    /// Serializes and sends one protocol message to the server.
    pub fn send_message(&mut self, message: &GameMessage) -> Result<(), BoxedError> {
        let bytes =
            bincode::serde::encode_to_vec(message, bincode::config::standard()).map_err(|e| {
                log::error!("Failed to serialize message: {e}");
                Box::new(e) as Box<dyn std::error::Error + Send + Sync>
            })?;

        self.client.send_message(message.channel(), bytes);
        Ok(())
    }

    /// Returns whether the client has a transport, so it is connecting,
    /// connected, or lost its connection.
    pub(crate) fn has_transport(&self) -> bool {
        self.transport.is_some()
    }

    /// Whether that transport is Steam, also once the connection is lost.
    pub(crate) fn is_over_steam(&self) -> bool {
        match self.transport {
            #[cfg(feature = "steam")]
            Some(ClientTransport::Steam(_)) => true,
            Some(ClientTransport::Udp(_)) | None => false,
        }
    }

    /// Returns whether the client is fully connected.
    pub fn is_connected(&self) -> bool {
        let connected = self.client.is_connected();
        if connected {
            log::trace!("Client is connected");
        }
        connected
    }

    /// Returns whether the client is currently connecting.
    pub fn is_connecting(&self) -> bool {
        let connecting = self.client.is_connecting();
        if connecting {
            log::trace!("Client is connecting...");
        }
        connecting
    }

    /// Returns whether the client is disconnected.
    pub fn is_disconnected(&self) -> bool {
        let disconnected = self.client.is_disconnected();
        if disconnected {
            log::trace!("Client is disconnected");
        }
        disconnected
    }

    /// Returns the current round-trip time estimate.
    pub fn rtt(&self) -> Duration {
        Duration::from_secs_f64(self.client.rtt())
    }

    /// Returns this client's assigned network ID once transport exists.
    pub fn client_id(&self) -> Option<ClientId> {
        Some(match self.transport.as_ref()? {
            ClientTransport::Udp(transport) => transport.client_id(),
            #[cfg(feature = "steam")]
            ClientTransport::Steam(guest) => guest.client_id(),
        })
    }

    /// Returns the last known list of other connected peer IDs.
    pub fn client_ids(&self) -> Vec<ClientId> {
        self.client_ids.clone()
    }
}

impl Drop for Client {
    /// Tells the server this client left, so the host reports
    /// [`NetEvent::PeerDisconnected`](crate::net::NetEvent::PeerDisconnected)
    /// at once instead of when the connection times out.
    fn drop(&mut self) {
        match &mut self.transport {
            Some(ClientTransport::Udp(transport)) => transport.disconnect(),
            #[cfg(feature = "steam")]
            Some(ClientTransport::Steam(guest)) => guest.disconnect(),
            None => {}
        }
    }
}
