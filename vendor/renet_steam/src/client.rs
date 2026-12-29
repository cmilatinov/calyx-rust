use super::MAX_MESSAGE_BATCH_SIZE;
use renet::RenetClient;
use std::time::{Duration, Instant};
use steamworks::{
    networking_sockets::{InvalidHandle, NetConnection},
    networking_types::{
        AppNetConnectionEnd, NetConnectionEnd, NetConnectionRealTimeInfo, NetworkingConnectionState, NetworkingIdentity, SendFlags,
    },
    Client, SteamError, SteamId,
};

enum ConnectionState {
    Connected {
        connection: NetConnection,
    },
    /// Without a reason if Steam gave none.
    Disconnected {
        end_reason: Option<NetConnectionEnd>,
    },
}

#[cfg_attr(feature = "bevy", derive(bevy_ecs::resource::Resource))]
pub struct SteamClientTransport {
    client: Client,
    state: ConnectionState,
    last_heard: Instant,
}

impl SteamClientTransport {
    pub fn new(client: Client, steam_id: &SteamId) -> Result<Self, InvalidHandle> {
        let options = Vec::new();
        let connection = client
            .networking_sockets()
            .connect_p2p(NetworkingIdentity::new_steam_id(*steam_id), 0, options)?;
        Ok(Self {
            client,
            state: ConnectionState::Connected { connection },
            last_heard: Instant::now(),
        })
    }

    /// Returns the duration since the client last received a packet, or since it began
    /// to connect.
    pub fn time_since_last_received_packet(&self) -> Duration {
        self.last_heard.elapsed()
    }

    /// How Steam rates the connection now.
    pub fn realtime_status(&self) -> Option<NetConnectionRealTimeInfo> {
        let ConnectionState::Connected { connection } = &self.state else {
            return None;
        };
        let sockets = self.client.networking_sockets();
        Some(sockets.get_realtime_connection_status(connection, 0).ok()?.0)
    }

    fn is_connected(&self) -> bool {
        let status = self.connection_state();

        status == NetworkingConnectionState::Connected
    }

    fn is_disconnected(&self) -> bool {
        let status = self.connection_state();
        status == NetworkingConnectionState::ClosedByPeer
            || status == NetworkingConnectionState::ProblemDetectedLocally
            || status == NetworkingConnectionState::None
    }

    fn is_connecting(&self) -> bool {
        let status = self.connection_state();
        status == NetworkingConnectionState::Connecting || status == NetworkingConnectionState::FindingRoute
    }

    fn connection_state(&self) -> NetworkingConnectionState {
        let connection = match &self.state {
            ConnectionState::Connected { connection } => connection,
            ConnectionState::Disconnected { .. } => {
                return NetworkingConnectionState::None;
            }
        };

        let Ok(info) = self.client.networking_sockets().get_connection_info(connection) else {
            return NetworkingConnectionState::None;
        };

        match info.state() {
            Ok(state) => state,
            Err(_) => NetworkingConnectionState::None,
        }
    }

    pub fn disconnect_reason(&self) -> Option<NetConnectionEnd> {
        let connection = match &self.state {
            ConnectionState::Connected { connection } => connection,
            ConnectionState::Disconnected { end_reason, .. } => {
                return *end_reason;
            }
        };

        if let Ok(info) = self.client.networking_sockets().get_connection_info(connection) {
            return info.end_reason();
        }

        None
    }

    pub fn client_id(&self, steam_client: &steamworks::Client) -> u64 {
        steam_client.user().steam_id().raw()
    }

    pub fn disconnect(&mut self) {
        if matches!(self.state, ConnectionState::Disconnected { .. }) {
            return;
        }

        let disconnect_state = ConnectionState::Disconnected {
            end_reason: Some(NetConnectionEnd::App(AppNetConnectionEnd::generic_normal())),
        };
        let old_state = std::mem::replace(&mut self.state, disconnect_state);
        if let ConnectionState::Connected { connection } = old_state {
            connection.close(
                NetConnectionEnd::App(AppNetConnectionEnd::generic_normal()),
                Some("Client disconnected"),
                false,
            );
        }
    }

    pub fn update(&mut self, client: &mut RenetClient) {
        if self.is_disconnected() {
            // Mark the client as disconnected if an error occured in the transport layer
            client.disconnect_due_to_transport();

            if let ConnectionState::Connected { connection } = &self.state {
                let end_reason = self
                    .client
                    .networking_sockets()
                    .get_connection_info(connection)
                    .ok()
                    .and_then(|info| info.end_reason());

                self.state = ConnectionState::Disconnected { end_reason };
            }

            return;
        };

        if self.is_connected() {
            client.set_connected();
        } else if self.is_connecting() {
            client.set_connecting();
        }

        let ConnectionState::Connected { connection } = &mut self.state else {
            unreachable!()
        };

        if let Ok(messages) = connection.receive_messages(MAX_MESSAGE_BATCH_SIZE) {
            if !messages.is_empty() {
                self.last_heard = Instant::now();
            }
            messages.iter().for_each(|message| {
                client.process_packet(message.data());
            });
        }
    }

    pub fn send_packets(&mut self, client: &mut RenetClient) -> Result<(), SteamError> {
        if self.is_disconnected() {
            return Err(SteamError::NoConnection);
        }

        if self.is_connecting() {
            return Ok(());
        }

        let ConnectionState::Connected { connection } = &mut self.state else {
            unreachable!()
        };
        let packets = client.get_packets_to_send();
        for packet in packets {
            connection.send_message(&packet, SendFlags::UNRELIABLE)?;
        }

        connection.flush_messages()
    }
}
