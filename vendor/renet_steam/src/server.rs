use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
    time::{Duration, Instant},
};

use renet::{ClientId, RenetServer};
use steamworks::{
    networking_sockets::{InvalidHandle, ListenSocket, NetConnection},
    networking_types::{
        AppNetConnectionEnd, ListenSocketEvent, NetConnectionEnd, NetConnectionRealTimeInfo, NetworkingConfigEntry, SendFlags,
    },
    Client, FriendFlags, LobbyId, SteamId,
};

use super::MAX_MESSAGE_BATCH_SIZE;

pub enum AccessPermission {
    /// Everyone can connect
    Public,
    /// No one can connect
    Private,
    /// Only friends from the host can connect
    FriendsOnly,
    /// Only user from this list can connect
    InList(HashSet<SteamId>),
    /// Users that are in the lobby can connect
    InLobby(LobbyId),
}

pub struct SteamServerConfig {
    pub max_clients: usize,
    pub access_permission: AccessPermission,
}

#[cfg_attr(feature = "bevy", derive(bevy_ecs::resource::Resource))]
pub struct SteamServerTransport {
    client: Client,
    listen_socket: Mutex<ListenSocket>,
    max_clients: usize,
    access_permission: AccessPermission,
    connections: HashMap<ClientId, NetConnection>,
    /// When each connected client was last heard.
    last_heard: HashMap<ClientId, Instant>,
    /// Why clients that are gone are gone, until somebody asks.
    end_reasons: HashMap<ClientId, NetConnectionEnd>,
    /// Why connections were refused, until somebody asks.
    refusals: Vec<&'static str>,
}

impl SteamServerTransport {
    pub fn new(client: Client, config: SteamServerConfig) -> Result<Self, InvalidHandle> {
        let options: Vec<NetworkingConfigEntry> = Vec::new();
        let listen_socket = client.networking_sockets().create_listen_socket_p2p(0, options)?;

        Ok(Self {
            client,
            listen_socket: Mutex::new(listen_socket),
            max_clients: config.max_clients,
            access_permission: config.access_permission,
            connections: HashMap::new(),
            last_heard: HashMap::new(),
            end_reasons: HashMap::new(),
            refusals: Vec::new(),
        })
    }

    pub fn max_clients(&self) -> usize {
        self.max_clients
    }

    /// Update the access permission to the server,
    /// this change only applies to new connections.
    pub fn set_access_permissions(&mut self, access_permission: AccessPermission) {
        self.access_permission = access_permission;
    }

    /// Why Steam says that the client is gone, once. `None` for one that this side
    /// disconnected.
    pub fn take_end_reason(&mut self, client_id: ClientId) -> Option<NetConnectionEnd> {
        self.end_reasons.remove(&client_id)
    }

    /// Why connections were refused since the last call.
    pub fn take_refusals(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.refusals)
    }

    /// Returns the duration since the connected client last received a packet.
    pub fn time_since_last_received_packet(&self, client_id: ClientId) -> Option<Duration> {
        self.last_heard.get(&client_id).map(Instant::elapsed)
    }

    /// How Steam rates the connection to the client now.
    pub fn realtime_status(&self, client_id: ClientId) -> Option<NetConnectionRealTimeInfo> {
        let connection = self.connections.get(&client_id)?;
        let sockets = self.client.networking_sockets();
        Some(sockets.get_realtime_connection_status(connection, 0).ok()?.0)
    }

    /// Disconnects a client from the server.
    pub fn disconnect_client(&mut self, client_id: ClientId, server: &mut RenetServer, flush_last_packets: bool) {
        if let Some((_key, value)) = self.connections.remove_entry(&client_id) {
            let _ = value.close(
                NetConnectionEnd::App(AppNetConnectionEnd::generic_normal()),
                Some("Client was kicked"),
                flush_last_packets,
            );
        }
        server.remove_connection(client_id);
    }

    /// Disconnects all active clients including the host client from the server.
    pub fn disconnect_all(&mut self, server: &mut RenetServer, flush_last_packets: bool) {
        let keys = self.connections.keys().cloned().collect::<Vec<ClientId>>();
        for client_id in keys {
            let _ = self.connections.remove_entry(&client_id).unwrap().1.close(
                NetConnectionEnd::App(AppNetConnectionEnd::generic_normal()),
                Some("Client was kicked"),
                flush_last_packets,
            );
            server.remove_connection(client_id);
        }
    }

    /// Update server connections, and receive packets from the network.
    pub fn update(&mut self, server: &mut RenetServer) {
        let listen_socket = self.listen_socket.lock().unwrap();
        while let Some(event) = listen_socket.try_receive_event() {
            match event {
                ListenSocketEvent::Connected(event) => {
                    if let Some(steam_id) = event.remote().steam_id() {
                        // Its game crashed, and it is back before anybody noticed. Nothing
                        // of the connection from before fits this one.
                        server.remove_connection(steam_id.raw());
                        server.add_connection(steam_id.raw());
                        self.connections.insert(steam_id.raw(), event.take_connection());
                        self.last_heard.insert(steam_id.raw(), Instant::now());
                        self.end_reasons.remove(&steam_id.raw());
                    }
                }
                ListenSocketEvent::Disconnected(event) => {
                    if let Some(steam_id) = event.remote().steam_id() {
                        server.remove_connection(steam_id.raw());
                        self.last_heard.remove(&steam_id.raw());
                        if self.connections.remove(&steam_id.raw()).is_some() {
                            self.end_reasons.insert(steam_id.raw(), event.end_reason());
                        }
                    }
                }
                ListenSocketEvent::Connecting(event) => {
                    let steam_id = event.remote().steam_id();
                    let is_back = steam_id.is_some_and(|it| self.connections.contains_key(&it.raw()));
                    if server.connected_clients() >= self.max_clients && !is_back {
                        event.reject(
                            NetConnectionEnd::App(AppNetConnectionEnd::generic_normal()),
                            Some("Too many clients"),
                        );
                        self.refusals.push("Too many clients");
                        continue;
                    }

                    let Some(steam_id) = steam_id else {
                        event.reject(
                            NetConnectionEnd::App(AppNetConnectionEnd::generic_normal()),
                            Some("Invalid steam id"),
                        );
                        self.refusals.push("Invalid steam id");
                        continue;
                    };

                    let friends = self.client.friends();
                    let matchmaking = self.client.matchmaking();
                    let permitted = match &self.access_permission {
                        AccessPermission::Public => true,
                        AccessPermission::Private => false,
                        AccessPermission::FriendsOnly => {
                            let friend = friends.get_friend(steam_id);
                            friend.has_friend(FriendFlags::IMMEDIATE)
                        }
                        AccessPermission::InList(list) => list.contains(&steam_id),
                        AccessPermission::InLobby(lobby) => {
                            let users_in_lobby = matchmaking.lobby_members(*lobby);
                            users_in_lobby.contains(&steam_id)
                        }
                    };

                    if permitted {
                        if let Err(e) = event.accept() {
                            log::error!("Failed to accept connection: {e}");
                        }
                    } else {
                        event.reject(NetConnectionEnd::App(AppNetConnectionEnd::generic_normal()), Some("Not allowed"));
                        self.refusals.push("Not allowed");
                    }
                }
            }
        }

        for (client_id, connection) in self.connections.iter_mut() {
            // TODO this allocates on the side of steamworks.rs and should be avoided, PR needed
            if let Ok(messages) = connection.receive_messages(MAX_MESSAGE_BATCH_SIZE) {
                if !messages.is_empty() {
                    self.last_heard.insert(*client_id, Instant::now());
                }
                messages.iter().for_each(|message| {
                    if let Err(e) = server.process_packet_from(message.data(), *client_id) {
                        log::error!("Error while processing payload: {e}");
                    };
                });
            }
        }

        for disconnection_id in server.disconnections_id() {
            server.remove_connection(disconnection_id);
            self.last_heard.remove(&disconnection_id);
            if let Some(connection) = self.connections.remove(&disconnection_id) {
                connection.close(NetConnectionEnd::App(AppNetConnectionEnd::generic_normal()), Some("Renet"), false);
            }
        }
    }

    /// Send packets to connected clients.
    pub fn send_packets(&mut self, server: &mut RenetServer) {
        'clients: for client_id in server.clients_id() {
            let Some(connection) = self.connections.get(&client_id) else {
                log::error!("Error while sending packet: connection not found");
                continue;
            };
            let packets = server.get_packets_to_send(client_id).unwrap();
            // TODO: while this works fine we should probaly use the send_messages function from the listen_socket
            for packet in packets {
                if let Err(e) = connection.send_message(&packet, SendFlags::UNRELIABLE) {
                    log::error!("Failed to send packet: {e}");
                    continue 'clients;
                }
            }

            if let Err(e) = connection.flush_messages() {
                log::error!("Failed flush messages: {e}");
            }
        }
    }
}
