//! Message handlers that apply the replication protocol to the scene and the
//! local peer: connections, ownership transfers, prefab spawns, destroys,
//! component enabled states and join snapshots.
//!
//! [`Network::update_scene`](crate::net::Network::update_scene) runs them in
//! one FIFO pass over the queue through [`NetworkReplicationSync`].

use crate::component::ComponentTransform;
use crate::math::Transform;
use crate::net::client::Client;
use crate::net::game_message::{GameInbox, NetEvent, NetworkGameMessages};
use crate::net::object_index::NetworkObjectIndex;
use crate::net::server::Server;
use crate::net::{
    network_id_range, ComponentNetworkObject, GameMessage, MessageHandler, MessageHandlerResult,
    MessageSender, NetworkObjectId, ServerEvent, SnapshotEntry,
};
use crate::registries::Registries;
use crate::scene::{GameObject, Prefab, Scene};
use renet::ClientId;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// What the replication handlers read and change: the local peer's network
/// state and the scene it replicates.
pub(crate) struct ReplicationContext<'a> {
    /// Local client connection, its peer list and its id allocator.
    pub(crate) client: &'a mut Client,
    /// Local host server when running in listen-server mode.
    pub(crate) server: Option<&'a mut Server>,
    /// Client ID of the local peer, set once it is connected or hosting.
    pub(crate) local_id: &'a mut Option<ClientId>,
    /// Client ID of the host, set once this peer hosts or joined a session.
    pub(crate) host_id: &'a mut Option<ClientId>,
    /// Game messages and connection events waiting for the game.
    pub(crate) inbox: &'a mut GameInbox,
    /// Scene the replicated objects live in.
    pub(crate) scene: &'a mut Scene,
    /// The scene's network objects by id.
    pub(crate) objects: &'a mut NetworkObjectIndex,
    /// Registries spawned prefabs are loaded from.
    pub(crate) registries: &'a Registries,
}

impl ReplicationContext<'_> {
    /// What the log calls the peer `id`.
    pub(crate) fn player(&self, id: ClientId) -> String {
        match &self.server {
            Some(server) => server.player(id),
            None => self.client.player(id),
        }
    }
}

/// Message handler that offers each message to [`NetworkSceneSync`], then to
/// [`NetworkPrefabSync`], then to [`NetworkGameMessages`], so every scene
/// replication message and game message is handled in one FIFO pass over the
/// queue.
pub(crate) struct NetworkReplicationSync;

impl MessageHandler<ReplicationContext<'_>> for NetworkReplicationSync {
    fn handle_message(
        &mut self,
        context: &mut ReplicationContext,
        sender: MessageSender,
        message: &GameMessage,
    ) -> MessageHandlerResult {
        if let MessageHandlerResult::Consume =
            NetworkSceneSync.handle_message(context, sender, message)
        {
            return MessageHandlerResult::Consume;
        }
        if let MessageHandlerResult::Consume =
            NetworkPrefabSync.handle_message(context, sender, message)
        {
            return MessageHandlerResult::Consume;
        }
        NetworkGameMessages.handle_message(context, sender, message)
    }
}

/// Message handler that applies connection lifecycle and ownership-transfer
/// messages to scene and client state.
pub(crate) struct NetworkSceneSync;

impl MessageHandler<ReplicationContext<'_>> for NetworkSceneSync {
    fn handle_message(
        &mut self,
        context: &mut ReplicationContext,
        sender: MessageSender,
        message: &GameMessage,
    ) -> MessageHandlerResult {
        let ReplicationContext {
            client,
            server,
            local_id,
            host_id,
            inbox,
            scene,
            objects,
            ..
        } = context;
        match message {
            // `Server::update` already sent the client its `SelfConnected` and
            // join snapshot, the moment the transport reported it, so nothing
            // relayed before this pass reaches it ahead of the snapshot.
            GameMessage::ServerEvent(ServerEvent::ClientConnected { client_id }) => {
                if server.is_some() {
                    inbox.push_event(NetEvent::PeerConnected { peer: *client_id });
                }
                MessageHandlerResult::Consume
            }
            GameMessage::ServerEvent(ServerEvent::ClientDisconnected { client_id, why }) => {
                let Some(server) = server else {
                    return MessageHandlerResult::Consume;
                };
                inbox.push_event(NetEvent::PeerDisconnected {
                    peer: *client_id,
                    why: *why,
                });
                if let Err(e) = server.broadcast_message_except(
                    *client_id,
                    &GameMessage::ClientDisconnected {
                        client_id: *client_id,
                        why: *why,
                    },
                ) {
                    log::warn!("Failed to broadcast ClientDisconnected: {e}");
                }
                MessageHandlerResult::Consume
            }
            GameMessage::SelfConnected {
                clients,
                id_range,
                host_id: session_host_id,
                session,
            } => {
                **local_id = client.client_id();
                **host_id = Some(*session_host_id);
                client.enter(*id_range, *session_host_id, clients, *session);
                inbox.push_event(NetEvent::Connected);
                MessageHandlerResult::Consume
            }
            GameMessage::ClientConnected {
                client_id,
                id_range,
            } => {
                client.meet(*client_id, *id_range);
                inbox.push_event(NetEvent::PeerConnected { peer: *client_id });
                log::info!("{} is in the session", client.player(*client_id));
                MessageHandlerResult::Consume
            }
            GameMessage::ClientDisconnected { client_id, why } => {
                client.client_ids.retain(|&id| id != *client_id);
                inbox.push_event(NetEvent::PeerDisconnected {
                    peer: *client_id,
                    why: *why,
                });
                log::info!("The host says: {} {why}", client.player(*client_id));
                MessageHandlerResult::Consume
            }
            GameMessage::TransferOwnership {
                network_object_id,
                from_client_id,
                to_client_id,
            } => {
                let acting_client_id = sender.acting_client(*from_client_id);
                let Some(game_object) = find_network_object(objects, scene, *network_object_id)
                    .filter(|(_, owner_id)| *owner_id == acting_client_id)
                    .map(|(game_object, _)| game_object)
                else {
                    return MessageHandlerResult::Consume;
                };
                if let Some(server) = server {
                    log::trace!("SERVER - Transferring ownership");
                    server
                        .record_mut()
                        .transfer(*network_object_id, *to_client_id);
                    if let Err(e) = server.broadcast_message(message) {
                        log::warn!("Failed to broadcast TransferOwnership: {e}");
                    }
                }
                let transferred =
                    scene.write_component::<ComponentNetworkObject, _>(game_object, |c_netobj| {
                        c_netobj.owner_id = *to_client_id;
                    });
                if transferred.is_some() {
                    log::trace!("CLIENT - Transferring ownership");
                }
                MessageHandlerResult::Consume
            }
            _ => MessageHandlerResult::Ignore,
        }
    }
}

/// Message handler that applies prefab spawns, destroys, component enabled
/// states and join snapshots to the scene.
pub(crate) struct NetworkPrefabSync;

impl MessageHandler<ReplicationContext<'_>> for NetworkPrefabSync {
    fn handle_message(
        &mut self,
        context: &mut ReplicationContext,
        sender: MessageSender,
        message: &GameMessage,
    ) -> MessageHandlerResult {
        match message {
            GameMessage::SpawnPrefab {
                from_client_id,
                network_object_ids,
                prefab_id,
                place,
            } => {
                let acting_client_id = sender.acting_client(*from_client_id);
                let spawner = context.player(acting_client_id);
                let ReplicationContext {
                    server,
                    local_id,
                    scene,
                    objects,
                    registries,
                    ..
                } = context;
                // The server checks the ids before it instantiates or relays
                // anything, so a refused spawn reaches no peer.
                if let Some(server) = server {
                    if let Err(reason) = check_spawn_ids(
                        server,
                        scene,
                        objects,
                        acting_client_id,
                        network_object_ids,
                    ) {
                        log::warn!("Refused spawn of prefab {prefab_id} from {spawner}: {reason}");
                        return MessageHandlerResult::Consume;
                    }
                }
                let instantiate = (**local_id).is_some_and(|id| id != acting_client_id);
                if instantiate {
                    if let Err(reason) = instantiate_spawn(
                        scene,
                        registries,
                        acting_client_id,
                        *prefab_id,
                        network_object_ids,
                        *place,
                    ) {
                        log::warn!("Refused spawn of prefab {prefab_id} from {spawner}: {reason}");
                        return MessageHandlerResult::Consume;
                    }
                }
                // The server relays the spawn to every other client once it
                // has instantiated it like any other peer.
                if let Some(server) = server {
                    server.record_mut().spawn(
                        acting_client_id,
                        *prefab_id,
                        network_object_ids,
                        *place,
                    );
                    if let Err(e) = server.broadcast_message_except(acting_client_id, message) {
                        log::warn!("Failed to broadcast SpawnPrefab: {e}");
                    }
                }
                MessageHandlerResult::Consume
            }
            // Handled in the same pass as `SpawnPrefab`, so a destroy that
            // follows a spawn is applied and relayed after it.
            GameMessage::DestroyGameObject { .. } => {
                handle_destroy(context, sender, message);
                MessageHandlerResult::Consume
            }
            // In the same pass too, so a change that follows a spawn applies
            // to the spawned object.
            GameMessage::SetComponentEnabled { .. } => {
                handle_component_enabled(context, sender, message);
                MessageHandlerResult::Consume
            }
            GameMessage::JoinSnapshot { entries } => {
                // Only the server sends a snapshot, and never to the host.
                if sender != MessageSender::Server || context.server.is_some() {
                    log::warn!("Ignored a join snapshot not sent by the server");
                } else if context.local_id.is_none() {
                    // `SelfConnected` travels ahead of the snapshot on the
                    // same ordered channel, so this does not happen.
                    log::warn!("Ignored a join snapshot received before SelfConnected");
                } else {
                    for entry in entries {
                        apply_snapshot_entry(context, entry);
                    }
                }
                MessageHandlerResult::Consume
            }
            _ => MessageHandlerResult::Ignore,
        }
    }
}

/// Applies a `DestroyGameObject` request delivered by `sender`.
///
/// A request from a client that does not own the object is dropped. On the
/// server, an accepted request is relayed to every other client; the server
/// may not hold a copy of every object, so it relays requests for objects it
/// does not know and each receiving peer checks ownership itself.
pub(crate) fn handle_destroy(
    context: &mut ReplicationContext,
    sender: MessageSender,
    message: &GameMessage,
) {
    let GameMessage::DestroyGameObject {
        network_object_id,
        from_client_id,
    } = message
    else {
        return;
    };
    let acting_client_id = sender.acting_client(*from_client_id);
    let target = find_network_object(context.objects, context.scene, *network_object_id);
    if let Some((_, owner_id)) = target {
        if owner_id != acting_client_id {
            log::warn!(
                "Rejected destroy of network object {network_object_id} of {} from {}",
                context.player(owner_id),
                context.player(acting_client_id)
            );
            return;
        }
    }
    if let Some(server) = &mut context.server {
        server
            .record_mut()
            .destroy(*network_object_id, target.is_some());
        if let Err(e) = server.broadcast_message_except(acting_client_id, message) {
            log::warn!("Failed to broadcast DestroyGameObject: {e}");
        }
    }
    if let Some((game_object, _)) = target {
        context.scene.delete(game_object);
    }
}

/// Applies a `SetComponentEnabled` request delivered by `sender`, as
/// [`handle_destroy`] applies a destroy: a request from a client that does
/// not own the object is dropped, and the server relays an accepted one to
/// every other client, including for an object it does not hold.
pub(crate) fn handle_component_enabled(
    context: &mut ReplicationContext,
    sender: MessageSender,
    message: &GameMessage,
) {
    let GameMessage::SetComponentEnabled {
        network_object_id,
        from_client_id,
        component_uuid,
        enabled,
    } = message
    else {
        return;
    };
    let acting_client_id = sender.acting_client(*from_client_id);
    let target = find_network_object(context.objects, context.scene, *network_object_id);
    if let Some((_, owner_id)) = target {
        if owner_id != acting_client_id {
            log::warn!(
                "Rejected change of component {component_uuid} on network object \
                 {network_object_id} of {} from {}",
                context.player(owner_id),
                context.player(acting_client_id)
            );
            return;
        }
    }
    if let Some(server) = &mut context.server {
        // Only the state of an object some peer holds is kept for joiners.
        if target.is_some() || server.record().is_spawned(*network_object_id) {
            server.record_mut().set_component_enabled(
                *network_object_id,
                *component_uuid,
                *enabled,
            );
        }
        if let Err(e) = server.broadcast_message_except(acting_client_id, message) {
            log::warn!("Failed to broadcast SetComponentEnabled: {e}");
        }
    }
    if let Some((game_object, _)) = target {
        context
            .scene
            .set_component_enabled_dyn(game_object, *component_uuid, *enabled);
    }
}

/// Finds the game object carrying network object `network_object_id` and
/// returns it with its owner.
pub(super) fn find_network_object(
    objects: &mut NetworkObjectIndex,
    scene: &Scene,
    network_object_id: NetworkObjectId,
) -> Option<(GameObject, ClientId)> {
    let game_object = objects.find(scene, network_object_id)?;
    scene
        .read_component::<ComponentNetworkObject, _, _>(game_object, |c| c.owner_id)
        .map(|owner_id| (game_object, owner_id))
}

/// Applies one entry of the join snapshot the server sent.
///
/// Entries come from the server, so they skip the ownership checks of the
/// live messages: the server accepted each change when it happened.
fn apply_snapshot_entry(context: &mut ReplicationContext, entry: &SnapshotEntry) {
    let ReplicationContext {
        scene,
        objects,
        registries,
        ..
    } = context;
    match entry {
        SnapshotEntry::Destroy { network_object_id } => {
            if let Some((game_object, _)) = find_network_object(objects, scene, *network_object_id)
            {
                scene.delete(game_object);
            }
        }
        SnapshotEntry::Spawn {
            prefab_id,
            network_object_ids,
            owner_id,
            place,
        } => {
            if network_object_ids
                .values()
                .any(|&id| objects.get(scene, id).is_some())
            {
                log::debug!("Skipped snapshot spawn of prefab {prefab_id}: its ids already exist");
                return;
            }
            if let Err(reason) = instantiate_spawn(
                scene,
                registries,
                *owner_id,
                *prefab_id,
                network_object_ids,
                *place,
            ) {
                log::warn!("Refused snapshot spawn of prefab {prefab_id}: {reason}");
            }
        }
        SnapshotEntry::Owner {
            network_object_id,
            owner_id,
        } => {
            if let Some((game_object, _)) = find_network_object(objects, scene, *network_object_id)
            {
                scene.write_component::<ComponentNetworkObject, _>(game_object, |c_netobj| {
                    c_netobj.owner_id = *owner_id;
                });
            }
        }
        SnapshotEntry::ComponentEnabled {
            network_object_id,
            component_uuid,
            enabled,
        } => {
            if let Some((game_object, _)) = find_network_object(objects, scene, *network_object_id)
            {
                scene.set_component_enabled_dyn(game_object, *component_uuid, *enabled);
            }
        }
    }
}

/// Returns, in prefab order, the index of each object of the prefab instance
/// rooted at `root` that carries a [`ComponentNetworkObject`], with the
/// object. The index counts every object of the instance, depth first, so it
/// names the same object on every peer.
pub(super) fn prefab_network_objects(scene: &Scene, root: GameObject) -> Vec<(u32, GameObject)> {
    fn visit(
        scene: &Scene,
        game_object: GameObject,
        index: &mut u32,
        objects: &mut Vec<(u32, GameObject)>,
    ) {
        if scene
            .read_component::<ComponentNetworkObject, _, _>(game_object, |_| ())
            .is_some()
        {
            objects.push((*index, game_object));
        }
        *index += 1;
        for child in scene.children_ordered(game_object).collect::<Vec<_>>() {
            visit(scene, child, index, objects);
        }
    }
    let mut objects = Vec::new();
    visit(scene, root, &mut 0, &mut objects);
    objects
}

/// Deletes the prefab instance rooted at `root`, whose network objects are
/// `objects`.
///
/// Deletion waits for the next flush, so the instance first drops its network
/// objects: the index then forgets the prefab's ids, and no lookup resolves to
/// the discarded instance meanwhile.
pub(super) fn discard_instance(scene: &mut Scene, root: GameObject, objects: &[(u32, GameObject)]) {
    for (_, game_object) in objects {
        scene.remove_component::<ComponentNetworkObject>(*game_object);
    }
    scene.delete(root);
}

/// Gives each of `objects` its id from `ids` and `owner_id` as its owner.
pub(super) fn assign_network_ids(
    scene: &mut Scene,
    objects: &[(u32, GameObject)],
    owner_id: ClientId,
    ids: &HashMap<u32, NetworkObjectId>,
) {
    for (index, game_object) in objects {
        // Written through the scene so the network object index sees the id.
        scene.write_component::<ComponentNetworkObject, _>(*game_object, |c_netobj| {
            c_netobj.owner_id = owner_id;
            if let Some(&id) = ids.get(index) {
                c_netobj.id = id;
            }
        });
    }
}

/// Checks the ids of a spawn the server received from `client_id`.
///
/// Every id must come from the range the server reserved for `client_id`,
/// appear once in the spawn and belong to no object in `scene`. Ids from
/// another range are reserved by another peer, or by the scene for range 0.
///
/// Existing ids are looked up in the network object index, which follows the
/// scene's changes, without the scan [`NetworkObjectIndex::find`] repairs a
/// miss with: every id of a valid spawn misses.
fn check_spawn_ids(
    server: &Server,
    scene: &Scene,
    objects: &mut NetworkObjectIndex,
    client_id: ClientId,
    ids: &HashMap<u32, NetworkObjectId>,
) -> Result<(), String> {
    let Some(range) = server.id_range(client_id) else {
        return Err(String::from("its sender has no network object id range"));
    };
    let mut seen = HashSet::with_capacity(ids.len());
    let duplicated: BTreeSet<_> = ids.values().filter(|&&id| !seen.insert(id)).collect();
    if !duplicated.is_empty() {
        return Err(format!("it names ids {duplicated:?} more than once"));
    }
    let foreign: BTreeSet<_> = ids
        .values()
        .filter(|&&id| network_id_range(id) != range)
        .collect();
    if !foreign.is_empty() {
        return Err(format!(
            "ids {foreign:?} are outside its range {range}, reserved by another peer"
        ));
    }
    let existing: BTreeSet<_> = ids
        .values()
        .filter(|&&id| objects.get(scene, id).is_some())
        .collect();
    if !existing.is_empty() {
        return Err(format!("ids {existing:?} already exist in the scene"));
    }
    Ok(())
}

/// Puts the root of a spawned prefab at `place`, if the spawn names one.
pub(super) fn place_instance(scene: &mut Scene, root: GameObject, place: Option<Transform>) {
    if let Some(place) = place {
        scene.write_component::<ComponentTransform, _>(root, |c| c.transform = place);
    }
}

/// Instantiates a spawn of `prefab_id` received from `owner_id` at `place`
/// and gives its network objects the spawn's ids.
///
/// A spawn whose ids do not name exactly the prefab's network objects is
/// undone and refused, on the server and on every client: an object left
/// without an id would keep its prefab's, which other spawns share. A prefab
/// this peer cannot load is skipped; the server then relays the spawn after
/// checking only its ids, and each client that can load the prefab checks
/// the rest.
fn instantiate_spawn(
    scene: &mut Scene,
    registries: &Registries,
    owner_id: ClientId,
    prefab_id: uuid::Uuid,
    ids: &HashMap<u32, NetworkObjectId>,
    place: Option<Transform>,
) -> Result<(), String> {
    let Some(prefab_ref) = registries.assets().load_by_id::<Prefab>(prefab_id).ok() else {
        return Ok(());
    };
    let prefab = prefab_ref.read();
    let prefab_root = match scene.instantiate_prefab(&prefab, None) {
        Ok(prefab_root) => prefab_root,
        Err(err) => {
            log::warn!("Failed to instantiate spawned prefab {prefab_id}: {err}");
            return Ok(());
        }
    };
    let objects = prefab_network_objects(scene, prefab_root);
    let expected: BTreeSet<_> = objects.iter().map(|(index, _)| *index).collect();
    let named: BTreeMap<_, _> = ids.iter().collect();
    if !named.keys().copied().copied().eq(expected.iter().copied()) {
        discard_instance(scene, prefab_root, &objects);
        return Err(format!(
            "its ids {named:?} do not name the prefab's network objects {expected:?}"
        ));
    }
    // The spawning peer owns the replicated objects on every peer.
    assign_network_ids(scene, &objects, owner_id, ids);
    place_instance(scene, prefab_root, place);
    Ok(())
}
