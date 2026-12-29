//! A session's connections over Steam. No test covers this file, since tests
//! have no Steam client.

use super::{accounts_to_admit, JoinAttempts, LobbyLeavers};
use crate::error::BoxedError;
use crate::net::ending::Ending;
use crate::net::message::connection_config;
use crate::net::Departure;
use crate::steam::{LobbyId, LobbyMembership, Steam};
use renet::{ClientId, DisconnectReason, RenetClient, RenetServer};
use renet_steam::{
    AccessPermission, SteamClientTransport, SteamServerConfig, SteamServerTransport,
};
use std::sync::Arc;
use std::time::Duration;
use steamworks::networking_types::{NetConnectionEnd, NetConnectionRealTimeInfo};
use steamworks::SteamId;

/// How Steam rates a connection from 0 to 1, at this end and at the other.
fn quality(status: NetConnectionRealTimeInfo) -> Option<(f32, f32)> {
    let quality = (
        status.connection_quality_local(),
        status.connection_quality_remote(),
    );
    // It is negative until Steam knows.
    (quality.0 >= 0.0 && quality.1 >= 0.0).then_some(quality)
}

/// Steam's code for why a connection ended, and its name.
fn code(end: NetConnectionEnd) -> (i32, String) {
    (end.into(), format!("{end:?}"))
}

/// The host's end: its lobby and the connections of the lobby's members.
pub(in crate::net) struct SteamHost {
    client: steamworks::Client,
    lobby: Arc<LobbyMembership>,
    transport: SteamServerTransport,
    leavers: LobbyLeavers,
}

impl SteamHost {
    /// Listens at once, and admits players once the lobby is open.
    pub(in crate::net) fn new(steam: &Steam, max_players: u32) -> Result<Self, BoxedError> {
        let client = steam.client()?.clone();
        let lobby = steam.create_lobby(max_players)?;
        let config = SteamServerConfig {
            max_clients: max_players as usize,
            access_permission: AccessPermission::Private,
        };
        let transport = SteamServerTransport::new(client.clone(), config)
            .map_err(|_| "Steam could not listen for players")?;
        Ok(Self {
            client,
            lobby,
            transport,
            leavers: LobbyLeavers::default(),
        })
    }

    pub(in crate::net) fn host_id(&self) -> ClientId {
        self.client.user().steam_id().raw()
    }

    pub(in crate::net) fn lobby(&self) -> Option<LobbyId> {
        self.lobby.lobby()
    }

    pub(in crate::net) fn has_failed(&self) -> bool {
        self.lobby.has_failed()
    }

    pub(in crate::net) fn update(&mut self, server: &mut RenetServer) {
        if let Some(lobby) = self.lobby() {
            let members = self.client.matchmaking().lobby_members(lobby.into());
            let members: Vec<_> = members.into_iter().map(|member| member.raw()).collect();
            let connected = server.clients_id();
            self.leavers.look(&members, &connected);
            let admitted = accounts_to_admit(members, &connected)
                .into_iter()
                .map(SteamId::from_raw)
                .collect();
            self.transport
                .set_access_permissions(AccessPermission::InList(admitted));
        }
        self.transport.update(server);
        for reason in self.transport.take_refusals() {
            log::info!("Refused a connection: {reason}");
        }
    }

    /// The connected players that left the lobby since the last call. Steam takes out
    /// one whose game was killed long before the connection counts as lost.
    pub(in crate::net) fn take_lobby_leavers(&mut self) -> Vec<ClientId> {
        self.leavers.take()
    }

    pub(in crate::net) fn silence(&self, client_id: ClientId) -> Option<Duration> {
        self.transport.time_since_last_received_packet(client_id)
    }

    pub(in crate::net) fn quality(&self, client_id: ClientId) -> Option<(f32, f32)> {
        quality(self.transport.realtime_status(client_id)?)
    }

    pub(in crate::net) fn ending(
        &mut self,
        client_id: ClientId,
        reason: DisconnectReason,
        silent: Duration,
    ) -> Ending {
        let end = self.transport.take_end_reason(client_id);
        if reason != DisconnectReason::Transport {
            return Ending::broken(reason);
        }
        Ending::over_steam(end.map(code), true, silent)
    }

    pub(in crate::net) fn send_packets(&mut self, server: &mut RenetServer) {
        self.transport.send_packets(server);
    }

    pub(in crate::net) fn disconnect_all(&mut self, server: &mut RenetServer) {
        self.transport.disconnect_all(server, true);
    }
}

/// A guest's end: the lobby it enters, then the connection to the lobby's
/// host. It leaves the lobby as soon as that connection is lost or given up.
pub(in crate::net) struct SteamGuest {
    client: steamworks::Client,
    /// `None` once the session is over.
    lobby: Option<Arc<LobbyMembership>>,
    /// `None` until the lobby is entered and between two attempts.
    transport: Option<SteamClientTransport>,
    attempts: JoinAttempts,
    was_in_lobby: bool,
    /// What it did since the log was told.
    steps: Vec<String>,
    /// Why the session is over.
    ending: Option<Ending>,
}

impl SteamGuest {
    pub(in crate::net) fn new(steam: &mut Steam, lobby: LobbyId) -> Result<Self, BoxedError> {
        Ok(Self {
            client: steam.client()?.clone(),
            lobby: Some(steam.join_lobby(lobby)?),
            transport: None,
            attempts: JoinAttempts::default(),
            was_in_lobby: false,
            steps: Vec::new(),
            ending: None,
        })
    }

    pub(in crate::net) fn client_id(&self) -> ClientId {
        self.client.user().steam_id().raw()
    }

    pub(in crate::net) fn lobby(&self) -> Option<LobbyId> {
        self.lobby.as_ref()?.lobby()
    }

    pub(in crate::net) fn silence(&self) -> Duration {
        let transport = self.transport.as_ref();
        transport.map_or(Duration::ZERO, |transport| {
            transport.time_since_last_received_packet()
        })
    }

    pub(in crate::net) fn quality(&self) -> Option<(f32, f32)> {
        quality(self.transport.as_ref()?.realtime_status()?)
    }

    /// What it did since the last call, for the log.
    pub(in crate::net) fn take_steps(&mut self) -> Vec<String> {
        std::mem::take(&mut self.steps)
    }

    /// Why the session is over, once it is.
    pub(in crate::net) fn take_ending(&mut self) -> Option<Ending> {
        self.ending.take()
    }

    /// Goes on joining, or receives and sends. `renet` is disconnected once
    /// the session is over.
    pub(in crate::net) fn update(&mut self, duration: Duration, renet: &mut RenetClient) {
        if self.lobby.as_ref().is_some_and(|lobby| lobby.has_failed()) {
            let words = "the lobby is full, gone or closed";
            self.end(Ending::new(Departure::Refused, words, "Lobby"), renet);
        }
        let Some(lobby) = self.lobby() else {
            return;
        };
        if !std::mem::replace(&mut self.was_in_lobby, true) {
            self.steps.push("in the friend's lobby".into());
        }
        self.attempts.wait(duration);
        if self.transport.is_none() && self.attempts.is_due() {
            let host = self.client.matchmaking().lobby_owner(lobby.into());
            match SteamClientTransport::new(self.client.clone(), &host) {
                Ok(transport) => self.transport = Some(transport),
                Err(_) => self.connection_lost(renet),
            }
        }
        let Some(transport) = &mut self.transport else {
            return;
        };
        transport.update(renet);
        if renet.is_disconnected() {
            self.connection_lost(renet);
            return;
        }
        if renet.is_connected() {
            self.attempts.succeeded();
        }
        if let Err(error) = transport.send_packets(renet) {
            log::error!("Error sending packets: {error}");
        }
    }

    fn connection_lost(&mut self, renet: &mut RenetClient) {
        let ending = match renet.disconnect_reason() {
            None | Some(DisconnectReason::Transport) => {
                let transport = self.transport.as_ref();
                let end = transport.and_then(|transport| transport.disconnect_reason());
                Ending::over_steam(end.map(code), self.attempts.joined, self.silence())
            }
            Some(reason) => Ending::broken(reason),
        };
        if self.attempts.try_again() {
            self.steps.push(format!(
                "no connection yet, trying again. The host {ending}"
            ));
            self.disconnect();
            // A renet client that disconnected stays so.
            *renet = RenetClient::new(connection_config());
        } else {
            self.end(ending, renet);
        }
    }

    fn end(&mut self, ending: Ending, renet: &mut RenetClient) {
        self.ending = Some(ending);
        self.disconnect();
        self.lobby = None;
        renet.disconnect_due_to_transport();
    }

    pub(in crate::net) fn disconnect(&mut self) {
        if let Some(mut transport) = self.transport.take() {
            transport.disconnect();
        }
    }
}
