//! The connection to Steam, in [`Resources::steam`](crate::resource::Resources::steam).
//! See `docs/design/project/standalone-player.md#steam`.

#[cfg(any(feature = "steam", test))]
mod lobby;

#[cfg(feature = "steam")]
use crate::error::BoxedError;
#[cfg(feature = "steam")]
pub(crate) use lobby::LobbyMembership;
#[cfg(feature = "steam")]
use std::sync::{mpsc, Arc};

/// Steam's id of a lobby.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LobbyId(pub u64);

#[cfg(feature = "steam")]
impl From<LobbyId> for steamworks::LobbyId {
    fn from(lobby: LobbyId) -> Self {
        Self::from_raw(lobby.0)
    }
}

/// The player accepted a friend's invite or clicked "Join Game" on a friend in
/// Steam. The game decides whether to
/// [join the lobby](crate::net::Network::join_steam).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinRequest {
    pub lobby: LobbyId,
    /// The friend's Steam name.
    pub friend_name: String,
}

/// A friend of the player who is online in Steam.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamFriend {
    /// The id of the friend's account, which is also its id as a
    /// [peer](crate::net::Network::peers).
    pub id: u64,
    pub name: String,
    /// The lobby of this game the friend is in, for
    /// [`Network::join_steam`](crate::net::Network::join_steam).
    pub lobby: Option<LobbyId>,
}

/// The player's Steam client. Only the standalone player starts it, for a
/// project with a Steam app ID and an engine with the `steam` feature.
/// Everywhere else, the editor included, Steam is unavailable.
#[derive(Default)]
pub struct Steam {
    #[cfg(feature = "steam")]
    connection: Option<Connection>,
}

#[cfg(feature = "steam")]
struct Connection {
    client: steamworks::Client,
    joined_lobbies: lobby::JoinedLobbies,
    join_requests: mpsc::Receiver<steamworks::GameLobbyJoinRequested>,
    /// Fills `join_requests` until it is dropped.
    _on_join_request: steamworks::CallbackHandle,
}

impl Steam {
    /// Why a Steam session cannot start.
    pub(crate) const UNAVAILABLE: &'static str = "Steam is unavailable";

    /// Connects to the running Steam client as the game `app_id`, or logs why
    /// that failed. Does nothing without an app ID.
    #[doc(hidden)]
    pub fn start(app_id: Option<u32>) -> Self {
        let mut steam = Self::default();
        if let Some(app_id) = app_id {
            steam.connect(app_id);
        }
        steam
    }

    #[cfg(feature = "steam")]
    fn connect(&mut self, app_id: u32) {
        match steamworks::Client::init_app(app_id) {
            Ok(client) => {
                log::info!("Steam started with app ID {app_id}");
                // Takes a few seconds, which the first connection would wait.
                client.networking_utils().init_relay_network_access();
                let (sender, join_requests) = mpsc::channel();
                let on_join_request = client.register_callback(move |request| {
                    let _ = sender.send(request);
                });
                self.connection = Some(Connection {
                    client,
                    joined_lobbies: Default::default(),
                    join_requests,
                    _on_join_request: on_join_request,
                });
            }
            // Only the debug form holds the text Steam gave.
            Err(error) => {
                log::warn!("Steam did not start, so the game runs without it: {error:?}");
            }
        }
    }

    #[cfg(not(feature = "steam"))]
    fn connect(&mut self, app_id: u32) {
        log::warn!(
            "Steam did not start, so the game runs without it: the project sets Steam app ID \
             {app_id}, but the engine was built without its `steam` feature"
        );
    }

    /// Whether the game is connected to Steam.
    pub fn is_available(&self) -> bool {
        self.player_name().is_some()
    }

    /// The player's Steam name, or `None` when Steam is unavailable.
    pub fn player_name(&self) -> Option<String> {
        #[cfg(feature = "steam")]
        return Some(self.client().ok()?.friends().name());
        #[cfg(not(feature = "steam"))]
        None
    }

    /// The Steam name of the account `id`, which is a friend's or a
    /// [peer's](crate::net::Network::peers) in a Steam session. `None` when
    /// Steam is unavailable or does not know the name yet.
    pub fn name_of(&self, id: u64) -> Option<String> {
        #[cfg(feature = "steam")]
        {
            let account = steamworks::SteamId::from_raw(id);
            let name = self.client().ok()?.friends().get_friend(account).name();
            (!name.is_empty() && name != "[unknown]").then_some(name)
        }
        #[cfg(not(feature = "steam"))]
        {
            let _ = id;
            None
        }
    }

    /// The friends who are online, by name. Asks Steam about each friend, so a
    /// game that lists them asks every second or so and not in every frame.
    pub fn online_friends(&self) -> Vec<SteamFriend> {
        #[cfg(feature = "steam")]
        {
            let Ok(client) = self.client() else {
                return Vec::new();
            };
            let game = client.utils().app_id();
            let lobby = |friend: &steamworks::Friend| {
                let played = friend.game_played()?;
                let lobby = LobbyId(played.lobby.raw());
                (played.game.app_id() == game && lobby.0 != 0).then_some(lobby)
            };
            let friends = client.friends();
            let mut online: Vec<_> = friends
                .get_friends(steamworks::FriendFlags::IMMEDIATE)
                .into_iter()
                .filter(|friend| friend.state() != steamworks::FriendState::Offline)
                .map(|friend| SteamFriend {
                    id: friend.id().raw(),
                    name: friend.name(),
                    lobby: lobby(&friend),
                })
                .collect();
            online.sort_by_key(|friend| friend.name.to_lowercase());
            online
        }
        #[cfg(not(feature = "steam"))]
        Vec::new()
    }

    /// Invites the friend `id` to `lobby`, the one
    /// [`Network::lobby`](crate::net::Network::lobby) returns. The friend gets a
    /// message in Steam, and accepting it is a [`JoinRequest`] there. Returns
    /// whether Steam sent it. Needs no overlay.
    pub fn invite(&self, id: u64, lobby: LobbyId) -> bool {
        #[cfg(feature = "steam")]
        {
            use steamworks::sys;
            // SAFETY: Steam runs while a client exists, and `matchmaking` is then
            // its interface or null.
            self.client().is_ok()
                && unsafe {
                    let matchmaking = sys::SteamAPI_SteamMatchmaking_v009();
                    !matchmaking.is_null()
                        && sys::SteamAPI_ISteamMatchmaking_InviteUserToLobby(
                            matchmaking,
                            lobby.0,
                            id,
                        )
                }
        }
        #[cfg(not(feature = "steam"))]
        {
            let _ = (id, lobby);
            false
        }
    }

    /// Opens Steam's dialog to invite friends to `lobby`, the one
    /// [`Network::lobby`](crate::net::Network::lobby) returns. Does nothing
    /// when Steam is unavailable or its overlay is not in the game, as in one on
    /// Linux that Steam did not start. [`Steam::invite`] works there too.
    pub fn open_invite_dialog(&self, lobby: LobbyId) {
        #[cfg(feature = "steam")]
        if let Ok(client) = self.client() {
            client.friends().activate_invite_dialog(lobby.into());
        }
        #[cfg(not(feature = "steam"))]
        let _ = lobby;
    }

    /// Removes and returns the oldest join request the game has not taken.
    /// Requests wait until the game takes them.
    pub fn take_join_request(&mut self) -> Option<JoinRequest> {
        #[cfg(feature = "steam")]
        {
            let connection = self.connection.as_ref()?;
            let request = connection.join_requests.try_recv().ok()?;
            let friends = connection.client.friends();
            Some(JoinRequest {
                lobby: LobbyId(request.lobby_steam_id.raw()),
                friend_name: friends.get_friend(request.friend_steam_id).name(),
            })
        }
        #[cfg(not(feature = "steam"))]
        None
    }

    /// Handles what Steam sent since the last frame.
    #[doc(hidden)]
    pub fn run_callbacks(&self) {
        #[cfg(feature = "steam")]
        if let Ok(client) = self.client() {
            client.run_callbacks();
        }
    }
}

#[cfg(feature = "steam")]
impl Steam {
    pub(crate) fn client(&self) -> Result<&steamworks::Client, BoxedError> {
        match &self.connection {
            Some(connection) => Ok(&connection.client),
            None => Err(Self::UNAVAILABLE.into()),
        }
    }

    /// Asks Steam for a friends-only lobby for `max_players`, with this player
    /// in it.
    pub(crate) fn create_lobby(
        &self,
        max_players: u32,
    ) -> Result<Arc<LobbyMembership>, BoxedError> {
        if !(1..=250).contains(&max_players) {
            return Err(format!("a Steam lobby takes 1 to 250 players, not {max_players}").into());
        }
        let client = self.client()?;
        let membership = membership(client);
        let entered = membership.clone();
        client.matchmaking().create_lobby(
            steamworks::LobbyType::FriendsOnly,
            max_players,
            move |result| {
                if let Err(error) = &result {
                    log::warn!("Steam could not open a lobby: {error}");
                }
                entered.set_answer(result.ok().map(|lobby| LobbyId(lobby.raw())));
            },
        );
        Ok(membership)
    }

    /// Asks Steam to enter `lobby`.
    pub(crate) fn join_lobby(
        &mut self,
        lobby: LobbyId,
    ) -> Result<Arc<LobbyMembership>, BoxedError> {
        let connection = self.connection.as_mut().ok_or(Self::UNAVAILABLE)?;
        let client = &connection.client;
        Ok(connection.joined_lobbies.join(lobby, || {
            let membership = membership(client);
            let entered = membership.clone();
            client
                .matchmaking()
                .join_lobby(lobby.into(), move |result| {
                    if result.is_err() {
                        log::warn!("Steam could not enter the lobby: it is full, gone or closed");
                    }
                    entered.set_answer(result.ok().map(|_| lobby));
                });
            membership
        }))
    }
}

#[cfg(feature = "steam")]
fn membership(client: &steamworks::Client) -> Arc<LobbyMembership> {
    let client = client.clone();
    LobbyMembership::new(move |lobby| client.matchmaking().leave_lobby(lobby.into()))
}

#[cfg(test)]
mod tests;
