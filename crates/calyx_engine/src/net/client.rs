use crate::error::BoxedError;
use crate::net::message::{GameChannel, GameMessage};
#[cfg(feature = "steam")]
use crate::net::steam::SteamGuest;
use crate::net::{MessageQueue, MessageSender, NetworkIdAllocator};
use crate::steam::{LobbyId, Steam};
use renet::{ClientId, RenetClient};
use renet_netcode::{ClientAuthentication, NetcodeClientTransport};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::time::{Duration, SystemTime};

/// What carries a client's packets to the host.
enum ClientTransport {
    Udp(Box<NetcodeClientTransport>),
    #[cfg(feature = "steam")]
    Steam(SteamGuest),
}

/// Local Renet client plus its transport, once it connects to a host.
pub struct Client {
    client: RenetClient,
    transport: Option<ClientTransport>,
    pub(crate) client_ids: Vec<ClientId>,
    /// Allocates the local peer's network object ids from the range the
    /// server assigned it.
    pub(crate) network_ids: NetworkIdAllocator,
}

impl Default for Client {
    fn default() -> Self {
        Self {
            client: RenetClient::new(Default::default()),
            transport: None,
            client_ids: Default::default(),
            network_ids: Default::default(),
        }
    }
}

impl Client {
    /// Creates a disconnected client instance.
    pub fn new() -> Self {
        Self {
            client: RenetClient::new(Default::default()),
            transport: None,
            client_ids: Default::default(),
            network_ids: Default::default(),
        }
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
        log::info!("Connecting to server at {server_addr}");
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

        let client_id = Self::generate_client_id();
        log::trace!("Generated client ID: {client_id}");

        let authentication = ClientAuthentication::Unsecure {
            server_addr,
            client_id,
            user_data: None,
            protocol_id: GameMessage::PROTOCOL_ID,
        };

        let transport =
            NetcodeClientTransport::new(current_time, authentication, socket).map_err(|e| {
                log::error!("Failed to create transport: {e}");
                Box::new(e) as Box<dyn std::error::Error + Send + Sync>
            })?;
        self.transport = Some(ClientTransport::Udp(Box::new(transport)));

        log::info!("Successfully initialized client transport");
        Ok(())
    }

    /// Enters `lobby` and connects to its host over the following
    /// [`Client::update`] calls.
    #[cfg(feature = "steam")]
    pub(crate) fn connect_steam(
        &mut self,
        steam: &mut Steam,
        lobby: LobbyId,
    ) -> Result<(), BoxedError> {
        self.transport = Some(ClientTransport::Steam(SteamGuest::new(steam, lobby)?));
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
        let Self {
            client, transport, ..
        } = self;

        client.update(duration);

        match transport {
            Some(ClientTransport::Udp(transport)) => {
                if let Err(err) = transport.update(duration, client) {
                    log::error!("Error updating transport: {err:?}");
                }

                if let Err(err) = transport.send_packets(client) {
                    log::error!("Error sending packets: {err}");
                }
            }
            #[cfg(feature = "steam")]
            Some(ClientTransport::Steam(guest)) => guest.update(duration, client),
            None => {}
        }

        for channel in GameChannel::ALL {
            while let Some((message, _)) = client.receive_message(channel).and_then(|bytes| {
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
                queue.queue_message(MessageSender::Server, message);
            }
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
