use crate as calyx_engine;
use crate::assets::AssetHandle;
use crate::core::{AbsoluteTime, Time, TimeType};
use crate::error::BoxedError;
use crate::math::Transform;
use crate::net::client::{Client, THE_HOST};
use crate::net::game_message::{encode, send_outgoing, GameInbox, OutgoingMessage};
use crate::net::object_index::NetworkObjectIndex;
use crate::net::outgoing_syncs::OutgoingSyncs;
use crate::net::replication::{
    assign_network_ids, discard_instance, find_network_object, place_instance,
    prefab_network_objects, NetworkReplicationSync, ReplicationContext,
};
use crate::net::server::Server;
use crate::net::{
    network_id_range, ComponentNetworkObject, Departure, GameMessage, LinkState, MessageHandler,
    MessageHandlerResult, MessageQueue, MessageSender, NetEvent, NetMessage, NetworkIdRange,
    NetworkObjectId, Relay,
};
use crate::registries::Registries;
use crate::scene::{GameObject, Prefab, Scene};
use crate::steam::{LobbyId, Steam};
use crate::utils::TypeUuid;
use renet::ClientId;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;

/// High-level networking resource that owns the active client, optional host
/// server, protocol queue, and replication tick state.
///
/// Its fields are private to the `net` module: games and the rest of the
/// engine go through its methods.
#[derive(TypeUuid)]
#[uuid = "657869ba-a509-4340-89ae-f07d1eddf0db"]
pub struct Network {
    /// Local client connection and transport state.
    pub(super) client: Client,
    /// The id that a test gave this peer.
    #[cfg(any(test, feature = "test-support"))]
    test_id: Option<ClientId>,
    /// Local host server when running in listen-server mode.
    pub(super) server: Option<Server>,
    /// Shared queue of decoded protocol messages.
    pub(super) queue: MessageQueue,
    /// Client ID assigned to the local peer once connected or hosting.
    pub(super) local_id: Option<ClientId>,
    /// The scene's network objects by id; see [`NetworkObjectIndex`].
    pub(super) objects: NetworkObjectIndex,
    /// Client ID of the host, once this peer hosts or joined a session.
    pub(super) host_id: Option<ClientId>,
    /// Game messages and connection events waiting for the game to read.
    pub(super) inbox: GameInbox,
    /// Game messages the local peer sent, sent on by the next
    /// [`Network::update_scene`].
    outbox: Vec<OutgoingMessage>,
    /// The values of this peer's synchronized components, sent by the next tick.
    pub(super) syncs: OutgoingSyncs,
    /// Whether the loss of the client's connection was reported as a
    /// [`NetEvent::Disconnected`].
    reported_disconnect: bool,
    tick_rate: TimeType,
    tick_period: TimeType,
    accumulated_time: TimeType,
    /// Seconds of unscaled time since the last time-sync broadcast.
    tick_sync_timer: TimeType,
}

impl Default for Network {
    fn default() -> Self {
        Self::new(Self::DEFAULT_TICK_RATE_HZ)
    }
}

impl Network {
    const DEFAULT_TICK_RATE_HZ: f32 = 30.0;

    /// A frame of so many seconds looks like a bad connection to everybody else.
    const LONG_FRAME: TimeType = 0.25;

    /// Creates a network resource with a fixed replication tick rate.
    pub fn new(tick_rate: f32) -> Self {
        assert!(tick_rate > 0.0);
        Self {
            client: Default::default(),
            #[cfg(any(test, feature = "test-support"))]
            test_id: None,
            server: None,
            queue: Default::default(),
            local_id: None,
            objects: NetworkObjectIndex::default(),
            host_id: None,
            inbox: GameInbox::default(),
            outbox: Vec::new(),
            syncs: OutgoingSyncs::default(),
            reported_disconnect: false,
            tick_rate,
            tick_period: 1.0 / tick_rate,
            accumulated_time: 0.0,
            tick_sync_timer: 0.0,
        }
    }

    /// Starts a local host server and assigns a local client ID, and the
    /// first network object id range, to the host peer.
    pub fn host(&mut self, socket_addr: SocketAddr) -> Result<(), BoxedError> {
        self.start_hosting(Server::new(socket_addr, Client::generate_client_id())?)
    }

    /// Hosts a session for the player's Steam friends: opens a friends-only
    /// Steam lobby for `max_players`, this player included, and accepts only
    /// its members. Each peer's id is its Steam account's id.
    ///
    /// First leaves any earlier session. This peer hosts at once, and the
    /// lobby opens over the next frames: friends can be invited once
    /// [`Network::lobby`] has it. If Steam cannot open it, this peer stops
    /// hosting and gets a [`NetEvent::Disconnected`]. Fails when Steam is
    /// unavailable or `max_players` is not from 1 to 250.
    pub fn host_steam(&mut self, steam: &Steam, max_players: u32) -> Result<(), BoxedError> {
        self.leave();
        self.start_hosting(Server::over_steam(steam, max_players)?)
    }

    fn start_hosting(&mut self, mut server: Server) -> Result<(), BoxedError> {
        let local_id = server.host_id();
        let range = server
            .reserve_id_range(local_id)
            .ok_or("no network object id range left for the host")?;
        log::info!(
            "Hosting session {} {} as {}",
            server.session(),
            match server.udp_addr() {
                Some(address) => format!("at port {}", address.port()),
                None => "over Steam".into(),
            },
            server.player(local_id)
        );
        self.client = Client::default();
        self.client.network_ids.assign(range);
        self.server = Some(server);
        self.local_id = Some(local_id);
        self.start_session(Some(local_id));
        Ok(())
    }

    /// Leaves the session and its Steam lobby, if any. A host ends the
    /// session for everyone. Dropping the network does the same.
    pub fn leave(&mut self) {
        *self = Self {
            #[cfg(any(test, feature = "test-support"))]
            test_id: self.test_id,
            ..Self::new(self.tick_rate)
        };
    }

    /// Forgets the game messages and events of any earlier session.
    fn start_session(&mut self, host_id: Option<ClientId>) {
        self.host_id = host_id;
        self.inbox.clear();
        self.outbox.clear();
        self.syncs.clear();
        self.reported_disconnect = false;
    }

    /// Sends a game message along the route its value names, through
    /// [`NetMessage::relay`].
    ///
    /// The message leaves at the next [`Network::update_scene`], in send
    /// order with this peer's other game messages, on the reliable ordered
    /// channel. Returns `false`, sending nothing, before this peer hosts or
    /// joined a session, or when the message does not encode. The server
    /// enforces the route; see [`Relay`].
    pub fn send<M: NetMessage>(&mut self, message: M) -> bool {
        let relay = message.relay();
        self.send_via(relay, message)
    }

    /// Sends a game message along `relay` instead of the route its value
    /// names, as when a host replies to the one peer that asked; otherwise
    /// as [`Network::send`].
    pub fn send_via<M: NetMessage>(&mut self, relay: Relay, message: M) -> bool {
        if self.local_id.is_none() {
            return false;
        }
        let Some(outgoing) = encode(relay, &message) else {
            return false;
        };
        self.outbox.push(outgoing);
        true
    }

    /// Removes and returns every game message of type `M` delivered to this
    /// peer, in arrival order, each with the id of the peer that sent it.
    ///
    /// Messages wait until they are received, across ticks, so a game reads
    /// each type it expects whenever it is ready; messages of other types
    /// stay waiting. The server checked each message's route, so a message
    /// that names its sender as the [`Network::host_id`] came from the host.
    pub fn receive<M: NetMessage>(&mut self) -> Vec<(ClientId, M)> {
        self.inbox.take()
    }

    /// Removes and returns the connection changes since the last call, in
    /// the order they happened: peers joining and leaving, and on a client
    /// its own join and the loss of its connection.
    pub fn take_events(&mut self) -> Vec<NetEvent> {
        self.inbox.take_events()
    }

    /// Advances the networking tick loop and dispatches global protocol
    /// messages such as time sync.
    ///
    /// A tick runs from one call to the next: this call, then
    /// [`Network::update_scene`], then the synchronized component updates.
    /// Every handler has had its pass on a message by the next call, so this
    /// call first drops whatever is still queued, and any component sync the
    /// host did not relay, before polling new messages.
    pub fn update(&mut self, time: &mut Time) {
        let expired = self.queue.expire();
        if expired > 0 {
            log::trace!("Expired {expired} network messages no handler consumed");
        }
        if let Some(server) = &mut self.server {
            server.discard_component_syncs();
        }
        self.accumulated_time += time.static_duration().as_secs_f32();
        self.tick_sync_timer += time.static_delta_time();
        while self.accumulated_time >= self.tick_period {
            self.accumulated_time -= self.tick_period;
            let duration = Duration::from_secs_f32(self.tick_period);
            self.send_syncs();
            if let Some(server) = &mut self.server {
                server.update(&mut self.queue, duration);
                if self.tick_sync_timer >= 1.0 {
                    if let Err(e) = server.broadcast_message_except(
                        0,
                        &GameMessage::SyncTime {
                            current_time: time.time(),
                        },
                    ) {
                        log::warn!("Failed to broadcast time sync: {e}");
                    }
                    self.tick_sync_timer = 0.0;
                }
            }
            self.client.update(&mut self.queue, duration);
        }
        if self.server.is_none()
            && !self.reported_disconnect
            && self.client.has_transport()
            && self.client.is_disconnected()
        {
            self.reported_disconnect = true;
            let why = self.part_with_host();
            self.inbox.push_event(NetEvent::Disconnected { why });
        }
        if self.server.as_ref().is_some_and(Server::has_failed) {
            self.leave();
            let why = Departure::Refused;
            self.inbox.push_event(NetEvent::Disconnected { why });
        }
        self.watch(time.static_delta_time());
        self.queue.receive_messages(
            None,
            &mut TimeSyncContext {
                time,
                tick_rate: self.tick_rate,
            },
            &mut NetworkTimeSync,
        );
    }

    /// How many ticks have sent what the synchronized components of this peer have to say.
    pub(crate) fn sync_ticks(&self) -> u64 {
        self.syncs.ticks()
    }

    /// Sends what the synchronized components of this peer have to say in this tick.
    fn send_syncs(&mut self) {
        let Some(local_id) = self.local_id else {
            return;
        };
        for message in self.syncs.tick(local_id) {
            let result = match &mut self.server {
                Some(server) => server.broadcast_message_except(local_id, &message),
                None => self.client.send_message(&message),
            };
            if let Err(e) = result {
                log::warn!("Failed to send SyncComponent: {e}");
            }
        }
    }

    /// Sends `peer` the spawn that made the network object once more, with everything
    /// that changed about it since, as a client that joins gets it. A peer that still
    /// has the object ignores it. Only for the host. Returns whether there was such a
    /// spawn.
    pub fn spawn_again(&mut self, peer: ClientId, network_object_id: NetworkObjectId) -> bool {
        let Some(server) = &mut self.server else {
            return false;
        };
        let messages = server.record().messages_of(network_object_id);
        for message in &messages {
            if let Err(e) = server.send_message(peer, message) {
                log::warn!("Failed to send a spawn again: {e}");
                return false;
            }
        }
        !messages.is_empty()
    }

    /// Writes into the log why the connection to the host is over, and what it was
    /// like before if it was lost.
    fn part_with_host(&self) -> Departure {
        let Some(ending) = self.client.ending() else {
            return Departure::Lost;
        };
        // Whoever never got in finds no host, again and again.
        if ending.departure == Departure::Lost && self.local_id.is_some() {
            log::warn!("{THE_HOST} {ending}");
            for second in self.client.link_history() {
                log::info!("{second}");
            }
        } else {
            log::info!("{THE_HOST} {ending}");
        }
        ending.departure
    }

    /// Looks at the connections to the other peers, `passed` seconds after the last
    /// time, and at how long this peer itself was silent.
    fn watch(&mut self, passed: TimeType) {
        match &mut self.server {
            Some(server) => server.watch(passed),
            None => self.client.watch(passed),
        }
        if passed > Self::LONG_FRAME && !self.peers().is_empty() {
            log::warn!("This game stood still for {passed:.2} s, so nobody heard it");
        }
    }

    /// Applies queued scene-related replication messages.
    ///
    /// This consumes ownership, connection, prefab-spawn and destroy messages
    /// against `scene`, then relays the clients' component syncs on the host.
    /// Call this after [`Network::update`] in the main simulation loop.
    pub fn update_scene(&mut self, scene: &mut Scene, registries: &Registries) {
        let mut context = ReplicationContext {
            client: &mut self.client,
            server: self.server.as_mut(),
            local_id: &mut self.local_id,
            host_id: &mut self.host_id,
            inbox: &mut self.inbox,
            scene,
            objects: &mut self.objects,
            registries,
        };
        // Game messages sent since the last call, with the scene that names
        // their `ToOwnerOf` objects.
        send_outgoing(&mut context, std::mem::take(&mut self.outbox));
        // One pass over the queue, so lifecycle messages for the same object
        // (spawn, ownership transfer, destroy) apply in the order they were
        // sent, and game messages in order with them.
        self.queue
            .receive_messages(None, &mut context, &mut NetworkReplicationSync);
        // After the pass, so a spawn received with its first syncs is known.
        if let Some(server) = &mut self.server {
            server.relay_component_syncs(|network_object_id| {
                find_network_object(&mut self.objects, scene, network_object_id)
                    .map(|(_, owner_id)| owner_id)
            });
        }
    }

    /// Destroys `game_object` locally and tells the other peers to destroy
    /// their copy.
    ///
    /// Only the owner of a network object may destroy it, and the host may do it
    /// with one that a peer [left behind](Self::is_left_behind). Returns
    /// `false`, leaving the object in place, when the local peer has no id yet,
    /// the object has no [`ComponentNetworkObject`], or another peer owns it.
    pub fn destroy_game_object(&mut self, scene: &mut Scene, game_object: GameObject) -> bool {
        let Some(client_id) = self.local_id else {
            return false;
        };
        let Some((network_object_id, owner_id)) = scene
            .read_component::<ComponentNetworkObject, _, _>(game_object, |c| (c.id, c.owner_id))
        else {
            return false;
        };
        if owner_id != client_id && !self.is_left_behind(scene, game_object) {
            log::warn!(
                "Refusing to destroy network object {network_object_id} of {}",
                self.player(owner_id)
            );
            return false;
        }
        scene.delete(game_object);
        let message = GameMessage::DestroyGameObject {
            network_object_id,
            // The others check that its owner wants that.
            from_client_id: owner_id,
        };
        let result = match &mut self.server {
            Some(server) => {
                server.record_mut().destroy(network_object_id, true);
                server.broadcast_message(&message)
            }
            None => self.client.send_message(&message),
        };
        if let Err(e) = result {
            log::warn!("Failed to send DestroyGameObject: {e}");
        }
        true
    }

    /// Whether the owner of `game_object` is gone, as far as the host knows. Also if
    /// that peer went and came back with the same id, as over Steam, and was not given
    /// the object since.
    /// Such an object stays in every scene, and in the snapshot for those who join,
    /// until the host [destroys](Self::destroy_game_object) it.
    pub fn is_left_behind(&self, scene: &Scene, game_object: GameObject) -> bool {
        let Some(server) = &self.server else {
            return false;
        };
        let object = scene
            .read_component::<ComponentNetworkObject, _, _>(game_object, |c| (c.id, c.owner_id));
        let Some((id, owner)) = object else {
            return false;
        };
        let mut here = server.client_ids_iter().chain([server.host_id()]);
        let is_here = here.any(|peer| peer == owner);
        // Those of range 0 belong to the scene.
        network_id_range(id) != 0 && (!is_here || server.record().is_left_behind(id))
    }

    /// Enables or disables `game_object`'s component of type `component_uuid`
    /// locally and tells the other peers to do the same with their copy,
    /// through the server.
    ///
    /// Only the owner of a network object may change it. Returns `false`,
    /// changing nothing, when the local peer has no id yet, the object has no
    /// [`ComponentNetworkObject`], another peer owns it, or the scene refuses
    /// the change; see [`Scene::set_component_enabled_dyn`].
    pub fn set_component_enabled(
        &mut self,
        scene: &mut Scene,
        game_object: GameObject,
        component_uuid: uuid::Uuid,
        enabled: bool,
    ) -> bool {
        let Some(client_id) = self.local_id else {
            return false;
        };
        let Some((network_object_id, owner_id)) = scene
            .read_component::<ComponentNetworkObject, _, _>(game_object, |c| (c.id, c.owner_id))
        else {
            return false;
        };
        if owner_id != client_id {
            log::warn!(
                "Refusing to change component {component_uuid} of network object \
                 {network_object_id} of {}",
                self.player(owner_id)
            );
            return false;
        }
        if !scene.set_component_enabled_dyn(game_object, component_uuid, enabled) {
            return false;
        }
        let message = GameMessage::SetComponentEnabled {
            network_object_id,
            from_client_id: client_id,
            component_uuid,
            enabled,
        };
        let result = match &mut self.server {
            Some(server) => {
                server.record_mut().set_component_enabled(
                    network_object_id,
                    component_uuid,
                    enabled,
                );
                server.broadcast_message(&message)
            }
            None => self.client.send_message(&message),
        };
        if let Err(e) = result {
            log::warn!("Failed to send SetComponentEnabled: {e}");
        }
        true
    }

    /// Returns whether the local peer owns `game_object` for networking
    /// purposes.
    ///
    /// Objects without a [`ComponentNetworkObject`] are treated as locally
    /// owned; an object `scene` does not hold is not.
    pub fn owns(&self, scene: &Scene, game_object: GameObject) -> bool {
        if !scene.contains(game_object) {
            return false;
        }
        scene
            .read_component::<ComponentNetworkObject, _, _>(game_object, |c_netobj| {
                c_netobj.is_owner(self)
            })
            .unwrap_or(true)
    }

    /// Connects the local client to the server at `server_addr`.
    ///
    /// The connection completes over the following [`Network::update`]
    /// calls; [`Network::is_connected`] tells when it has.
    pub fn connect(&mut self, server_addr: SocketAddr) -> Result<(), BoxedError> {
        #[cfg(any(test, feature = "test-support"))]
        let client_id = self.test_id;
        #[cfg(not(any(test, feature = "test-support")))]
        let client_id = None;
        let client_id = client_id.unwrap_or_else(Client::generate_client_id);
        self.client.connect_as(server_addr, client_id)?;
        self.server = None;
        self.start_session(None);
        Ok(())
    }

    /// From now on this peer always [connects](Self::connect) with the id
    /// `client_id`, as it does over Steam. At an address it has a new one each time.
    #[cfg(any(test, feature = "test-support"))]
    pub fn always_be(&mut self, client_id: ClientId) {
        self.test_id = Some(client_id);
    }

    /// Enters the Steam `lobby` and connects to its host.
    ///
    /// First leaves any earlier session. The rest happens over the following
    /// frames and ends in a [`NetEvent::Connected`], or in a
    /// [`NetEvent::Disconnected`] when the lobby is full or gone or its host
    /// does not answer. A failed connection is tried again for 15 seconds, so
    /// a game need not retry. Fails when Steam is unavailable.
    pub fn join_steam(&mut self, steam: &mut Steam, lobby: LobbyId) -> Result<(), BoxedError> {
        self.leave();
        self.client.connect_steam(steam, lobby)
    }

    /// Returns the Steam lobby this peer is in, for
    /// [`Steam::open_invite_dialog`]. `None` while Steam still opens or
    /// enters it, once the session ended, and in a session over an address.
    pub fn lobby(&self) -> Option<LobbyId> {
        match &self.server {
            Some(server) => server.lobby(),
            None => self.client.lobby(),
        }
    }

    /// Whether this peer hosts over Steam or joined a host there. That stays so when the
    /// session ends, until the peer leaves it.
    pub(crate) fn is_over_steam(&self) -> bool {
        match &self.server {
            Some(server) => server.udp_addr().is_none(),
            None => self.client.is_over_steam(),
        }
    }

    /// Returns whether the local client is connected to a server.
    ///
    /// A host does not connect to its own server, so this stays `false` for
    /// it.
    pub fn is_connected(&self) -> bool {
        self.client.is_connected()
    }

    /// Returns the client ID of the local peer, once it is connected or
    /// hosting.
    pub fn local_id(&self) -> Option<ClientId> {
        self.local_id
    }

    /// Returns the client ID of the session's host: this peer's own id when
    /// it hosts, and on a client the id the server sent once it joined.
    pub fn host_id(&self) -> Option<ClientId> {
        self.host_id
    }

    /// Returns the ids of the other peers in the session: on the host every
    /// connected client, on a client the host and the other clients.
    pub fn peers(&self) -> Vec<ClientId> {
        match &self.server {
            Some(server) => server.client_ids(),
            None => self
                .host_id
                .into_iter()
                .chain(self.client.client_ids.iter().copied())
                .collect(),
        }
    }

    /// How many peers have come into the session since this one did. Whoever tells the
    /// others something only when it changes has to tell it again when this does: the
    /// newest has not heard it. The number of [peers](Self::peers) does not say so, as
    /// another one may have left at the same time.
    pub fn arrivals(&self) -> u32 {
        match &self.server {
            Some(server) => server.arrivals(),
            None => self.client.arrivals(),
        }
    }

    /// The number of a peer in the session, this one included, under which the log
    /// has it: the host is 1. `None` for a peer that is not known.
    pub fn number_of(&self, peer: ClientId) -> Option<NetworkIdRange> {
        match &self.server {
            Some(server) => server.id_range(peer),
            None => self.client.id_range(peer),
        }
    }

    /// What the log calls the peer. An id or a name does not belong into a log, as
    /// players send theirs around.
    fn player(&self, peer: ClientId) -> String {
        match &self.server {
            Some(server) => server.player(peer),
            None => self.client.player(peer),
        }
    }

    /// The short number the session has in the logs of all its peers.
    pub fn session(&self) -> Option<u32> {
        match &self.server {
            Some(server) => Some(server.session()),
            None => self.client.session(),
        }
    }

    /// How the connection to `peer` is. A client is only connected to its host.
    pub fn link(&self, peer: ClientId) -> Option<LinkState> {
        match &self.server {
            Some(server) => server.link(peer),
            None => (Some(peer) == self.host_id && self.is_connected()).then(|| self.client.link()),
        }
    }

    /// Writes into the log how far a peer is with joining the session, with the time
    /// since it began: on the host one of the clients, and on a client itself. The
    /// engine writes the steps until the join snapshot arrived.
    pub fn log_join_step(&self, peer: ClientId, step: &str) {
        match &self.server {
            Some(server) => server.log_join_step(peer, step),
            None => self.client.log_join_step(step),
        }
    }

    /// Returns the address the local host server is bound to, or `None` when
    /// this peer is not hosting or hosts over Steam.
    pub fn host_addr(&self) -> Option<SocketAddr> {
        self.server.as_ref().and_then(Server::udp_addr)
    }

    /// Returns whether this network resource is hosting a local server.
    pub fn is_host(&self) -> bool {
        self.server.is_some()
    }

    /// Returns the fixed tick period in seconds.
    pub fn tick_period(&self) -> TimeType {
        self.tick_period
    }

    /// Returns the fixed tick rate in hertz.
    pub fn tick_rate(&self) -> TimeType {
        self.tick_rate
    }

    /// Instantiates `prefab_ref` locally, assigns network object IDs from the
    /// local peer's range, and broadcasts the spawn to other peers.
    ///
    /// Returns `None` before the local peer has an id and a range, or when
    /// the range has too few ids left.
    pub fn instantiate_prefab(
        &mut self,
        scene: &mut Scene,
        prefab_ref: AssetHandle<Prefab>,
    ) -> Option<GameObject> {
        self.spawn_prefab(scene, prefab_ref, None)
    }

    /// [`Self::instantiate_prefab`] with the instance's root at `place`, on
    /// this peer and on every other from the first frame it is there.
    pub fn instantiate_prefab_at(
        &mut self,
        scene: &mut Scene,
        prefab_ref: AssetHandle<Prefab>,
        place: Transform,
    ) -> Option<GameObject> {
        self.spawn_prefab(scene, prefab_ref, Some(place))
    }

    fn spawn_prefab(
        &mut self,
        scene: &mut Scene,
        prefab_ref: AssetHandle<Prefab>,
        place: Option<Transform>,
    ) -> Option<GameObject> {
        let client_id = self.local_id?;
        self.client.network_ids.range()?;
        let prefab = prefab_ref.read();
        let prefab_root = match scene.instantiate_prefab(&prefab, None) {
            Ok(prefab_root) => prefab_root,
            Err(err) => {
                log::warn!("Failed to instantiate prefab {}: {err}", prefab_ref.id());
                return None;
            }
        };
        let objects = prefab_network_objects(scene, prefab_root);
        let mut network_object_ids = HashMap::with_capacity(objects.len());
        for &(index, _) in &objects {
            let Some(id) = self.client.network_ids.allocate() else {
                log::warn!(
                    "No network object ids left to spawn prefab {}",
                    prefab_ref.id()
                );
                discard_instance(scene, prefab_root, &objects);
                return None;
            };
            network_object_ids.insert(index, id);
        }
        assign_network_ids(scene, &objects, client_id, &network_object_ids);
        place_instance(scene, prefab_root, place);
        if let Some(server) = &mut self.server {
            server
                .record_mut()
                .spawn(client_id, prefab_ref.id(), &network_object_ids, place);
        }
        let message = GameMessage::SpawnPrefab {
            network_object_ids,
            from_client_id: client_id,
            prefab_id: prefab_ref.id(),
            place,
        };
        // A listen-server host has no connection of its own to send through.
        let result = match &mut self.server {
            Some(server) => server.broadcast_message(&message),
            None => self.client.send_message(&message),
        };
        if let Err(e) = result {
            log::warn!("Failed to send SpawnPrefab: {e}");
        }
        Some(prefab_root)
    }
}

/// What [`NetworkTimeSync`] reads and changes.
struct TimeSyncContext<'a> {
    /// Clock the server's time is written to.
    time: &'a mut Time,
    /// Replication tick rate in hertz, to account for one tick of latency.
    tick_rate: TimeType,
}

/// Message handler that sets the local clock from the server's time syncs.
struct NetworkTimeSync;

impl MessageHandler<TimeSyncContext<'_>> for NetworkTimeSync {
    fn handle_message(
        &mut self,
        context: &mut TimeSyncContext,
        _sender: MessageSender,
        message: &GameMessage,
    ) -> MessageHandlerResult {
        match message {
            GameMessage::SyncTime { current_time } => {
                context
                    .time
                    .set_time(*current_time + (1.0 / AbsoluteTime::from(context.tick_rate)));
                MessageHandlerResult::Consume
            }
            _ => MessageHandlerResult::Ignore,
        }
    }
}
