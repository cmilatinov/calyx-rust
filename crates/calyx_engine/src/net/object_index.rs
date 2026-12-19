use legion::storage::ComponentTypeId;
use legion::Entity;
use std::collections::{BTreeMap, HashMap};

use crate::component::ComponentID;
use crate::net::{ComponentNetworkObject, NetworkObjectId};
use crate::scene::{GameObject, Scene, SceneId};

/// Index of a scene's network objects by id.
///
/// The index observes the scene through its change journal: before each
/// lookup it reads the changes since its last one and updates the objects
/// whose [`ComponentNetworkObject`] was added, written or removed, and those
/// that left the scene. Given another scene, it reads that scene's journal
/// from the start. When the journal no longer holds every change it needs, it
/// starts over from a scan of the scene.
///
/// Every object that claims an id stays listed under it, so when two objects
/// briefly share an id (a prefab instance made from a live network object,
/// before it gets its own id) and one of them lets go, the id resolves to the
/// other again. A lookup returns the latest claimant. Inserting, removing
/// and looking up one object cost O(log k) for an id with k claimants.
#[derive(Debug, Default)]
pub(crate) struct NetworkObjectIndex {
    /// The scene the index follows and the journal cursor of its last read.
    followed: Option<(SceneId, u64)>,
    /// Claimants of each id, keyed by the order they claimed it in.
    by_id: HashMap<NetworkObjectId, BTreeMap<u64, GameObject>>,
    /// Id each indexed object claims, with the order it claimed it in, by the
    /// object's entity, which the journal names.
    by_entity: HashMap<Entity, (NetworkObjectId, u64)>,
    /// Order the next claim gets.
    next_claim: u64,
}

impl NetworkObjectIndex {
    /// Finds the game object carrying network object `network_object_id` in
    /// `scene`.
    ///
    /// A hit is checked against the object's component, and a miss or stale
    /// hit falls back to one scan of the scene that rebuilds the index.
    pub(crate) fn find(
        &mut self,
        scene: &Scene,
        network_object_id: NetworkObjectId,
    ) -> Option<GameObject> {
        if let Some(game_object) = self.get(scene, network_object_id) {
            if network_id(scene, game_object) == Some(network_object_id) {
                return Some(game_object);
            }
        }
        self.rebuild(scene);
        self.latest(network_object_id)
    }

    /// Returns the indexed game object for `network_object_id` in `scene`,
    /// after reading the scene's changes, without the check and scan of
    /// [`Self::find`].
    pub(crate) fn get(
        &mut self,
        scene: &Scene,
        network_object_id: NetworkObjectId,
    ) -> Option<GameObject> {
        self.follow(scene);
        self.latest(network_object_id)
    }

    /// Reads `scene`'s changes since the last read, or all of them for a
    /// scene the index did not follow yet, and scans the scene when they are
    /// not all available.
    fn follow(&mut self, scene: &Scene) {
        let journal = scene.change_journal();
        let cursor = match self.followed {
            Some((id, cursor)) if id == scene.id() => cursor,
            _ => {
                self.clear();
                0
            }
        };
        let Some(changes) = journal.since(cursor) else {
            self.rebuild(scene);
            return;
        };
        let network_object = ComponentTypeId::of::<ComponentNetworkObject>();
        // An object that leaves the scene ends with its ComponentID.
        let identity = ComponentTypeId::of::<ComponentID>();
        for (entity, component) in changes {
            if component == network_object || component == identity {
                self.refresh(scene, entity);
            }
        }
        self.followed = Some((scene.id(), journal.end()));
    }

    /// Brings `entity`'s entry up to date with its object's current
    /// [`ComponentNetworkObject`], or drops it when the object has none or
    /// left the scene.
    fn refresh(&mut self, scene: &Scene, entity: Entity) {
        let claim = scene
            .game_object_from_entity(entity)
            .and_then(|game_object| Some((network_id(scene, game_object)?, game_object)));
        match claim {
            Some((network_object_id, game_object)) => self.insert(network_object_id, game_object),
            None => self.remove(entity),
        }
    }

    /// Rebuilds the index from every object in `scene`.
    fn rebuild(&mut self, scene: &Scene) {
        self.clear();
        for game_object in scene.objects() {
            if let Some(network_object_id) = network_id(scene, game_object) {
                self.insert(network_object_id, game_object);
            }
        }
        self.followed = Some((scene.id(), scene.change_journal().end()));
    }

    /// Forgets every entry.
    fn clear(&mut self) {
        self.by_id.clear();
        self.by_entity.clear();
    }

    /// Records that `game_object` claims `network_object_id`, as its latest
    /// claimant, and forgets any other id it claimed.
    fn insert(&mut self, network_object_id: NetworkObjectId, game_object: GameObject) {
        self.remove(game_object.entity());
        let claim = self.next_claim;
        self.next_claim += 1;
        self.by_entity
            .insert(game_object.entity(), (network_object_id, claim));
        self.by_id
            .entry(network_object_id)
            .or_default()
            .insert(claim, game_object);
    }

    /// Forgets the id `entity`'s object claims, if any.
    fn remove(&mut self, entity: Entity) {
        let Some((network_object_id, claim)) = self.by_entity.remove(&entity) else {
            return;
        };
        if let Some(claimants) = self.by_id.get_mut(&network_object_id) {
            claimants.remove(&claim);
            if claimants.is_empty() {
                self.by_id.remove(&network_object_id);
            }
        }
    }

    /// Returns the latest claimant of `network_object_id`.
    fn latest(&self, network_object_id: NetworkObjectId) -> Option<GameObject> {
        self.by_id
            .get(&network_object_id)
            .and_then(|claimants| claimants.last_key_value())
            .map(|(_, &game_object)| game_object)
    }
}

/// Returns the network object id of `game_object`, if it has one.
fn network_id(scene: &Scene, game_object: GameObject) -> Option<NetworkObjectId> {
    scene.read_component::<ComponentNetworkObject, _, _>(game_object, |c| c.id)
}
