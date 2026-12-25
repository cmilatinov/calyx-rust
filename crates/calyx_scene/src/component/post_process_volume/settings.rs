//! Persistent per-view settings resolved directly from borrowed volume effects.

use std::collections::{HashMap, HashSet};
use std::fmt;

use crate::assets::post_process_profile::PostProcessProfile;
use crate::component::{
    ComponentGlobalPostProcessVolume, ComponentLocalPostProcessVolume, ComponentTonemap,
    PostProcessEffect, ReflectPostProcessEffect,
};
use crate::math::Transform;
use crate::reflect::type_registry::TypeRegistry;
use crate::reflect::ReflectDefault;
use crate::scene::{GameObject, Scene, SceneId};
use crate::utils::TypeUuid;
use legion::storage::ComponentTypeId;
use legion::{Entity, IntoQuery, Query};
use nalgebra_glm::Vec3;
use uuid::Uuid;

/// Storage for one effect, retained even during frames in which it is off.
pub struct EffectSlot {
    /// Whether a pass may read the effect this frame.
    pub active: bool,
    /// Whether the volumes have the effect active and
    /// [`PostProcessSettings::switch_off`] turned it off.
    pub switched_off: bool,
    /// The same concrete component type registered under the slot's UUID.
    pub effect: Box<dyn PostProcessEffect>,
}

/// The post-process volumes of one scene as plain values: the effects of the
/// selected global volume and every enabled local volume with its effects,
/// each volume's effects in the order they apply. The draw collection
/// gathers them once a frame and each view resolves its
/// [`PostProcessSettings`] from them at its own camera, so no view reads the
/// scene.
///
/// Collect into the same value each frame: the queries, the volumes and
/// their effect boxes are kept, also while a volume is off, and an effect is
/// copied into the box it had the frame before, so a frame allocates nothing
/// once every volume has been seen. The effects may be of types a project
/// assembly defines, so [`Self::clear`] them before a reload replaces it.
pub struct PostProcessVolumes {
    scene_id: Option<SceneId>,
    global_query: Query<(Entity, &'static ComponentGlobalPostProcessVolume)>,
    local_query: Query<(Entity, &'static ComponentLocalPostProcessVolume)>,
    global: VolumeEffects,
    /// The enabled local volumes are the first `local_count`; the rest keep
    /// their storage for later frames.
    local: Vec<LocalVolume>,
    local_count: usize,
    global_ties: HashSet<i32>,
}

/// A local volume, with what deciding how strongly it applies at a camera
/// needs.
struct LocalVolume {
    object: GameObject,
    id: Uuid,
    transform: Transform,
    volume: ComponentLocalPostProcessVolume,
    effects: VolumeEffects,
}

/// The effects one volume applies, in order: the first `count` boxes. The
/// rest keep their storage for later frames.
#[derive(Default)]
struct VolumeEffects {
    boxes: Vec<Box<dyn PostProcessEffect>>,
    count: usize,
}

impl VolumeEffects {
    fn iter(&self) -> impl Iterator<Item = &dyn PostProcessEffect> {
        self.boxes[..self.count]
            .iter()
            .map(|effect| effect.as_ref())
    }
}

impl Default for PostProcessVolumes {
    fn default() -> Self {
        Self {
            scene_id: None,
            global_query: <(Entity, &ComponentGlobalPostProcessVolume)>::query(),
            local_query: <(Entity, &ComponentLocalPostProcessVolume)>::query(),
            global: Default::default(),
            local: Vec::new(),
            local_count: 0,
            global_ties: HashSet::new(),
        }
    }
}

impl PostProcessVolumes {
    /// The volumes of `scene`, in a fresh value.
    pub fn collect(scene: &Scene) -> Self {
        let mut volumes = Self::default();
        volumes.collect_into(scene);
        volumes
    }

    /// Replaces the volumes with those of `scene`.
    pub fn collect_into(&mut self, scene: &Scene) {
        if self.scene_id != Some(scene.id()) {
            // Legion retains layout matches per world. Keep only the current
            // scene, rather than every play snapshot it ever collected.
            self.global_query = <(Entity, &ComponentGlobalPostProcessVolume)>::query();
            self.local_query = <(Entity, &ComponentLocalPostProcessVolume)>::query();
            self.scene_id = Some(scene.id());
        }
        let selection = select_volume(self.global_query.iter(scene.world()).map(
            |(entity, volume)| {
                (
                    scene.is_type_enabled(
                        *entity,
                        ComponentTypeId::of::<ComponentGlobalPostProcessVolume>(),
                    ),
                    volume.priority,
                    *entity,
                )
            },
        ));
        if let Some(priority) = selection.tie {
            if self.global_ties.insert(priority) {
                warn_global_tie(priority);
            }
        }
        self.global.count = 0;
        if let Some(volume) = selection
            .selected
            .and_then(|entity| scene.game_object_from_entity(entity))
        {
            copy_volume_effects(scene, volume, &mut self.global);
        }

        let mut index = 0;
        for (entity, volume) in self.local_query.iter(scene.world()) {
            if !scene.is_type_enabled(
                *entity,
                ComponentTypeId::of::<ComponentLocalPostProcessVolume>(),
            ) {
                continue;
            }
            let Some(object) = scene.game_object_from_entity(*entity) else {
                continue;
            };
            let transform = scene.world_transform(object);
            if index == self.local.len() {
                self.local.push(LocalVolume {
                    object,
                    id: scene.uuid(object),
                    transform,
                    volume: volume.clone(),
                    effects: Default::default(),
                });
            } else {
                let local = &mut self.local[index];
                local.object = object;
                local.id = scene.uuid(object);
                local.transform = transform;
                local.volume.clone_from(volume);
            }
            copy_volume_effects(scene, object, &mut self.local[index].effects);
            index += 1;
        }
        self.local_count = index;
    }

    /// Drops every effect.
    pub fn clear(&mut self) {
        self.global = Default::default();
        self.local.clear();
        self.local_count = 0;
    }

    /// The enabled local volumes.
    fn local(&self) -> &[LocalVolume] {
        &self.local[..self.local_count]
    }
}

/// Copies the effects `object`'s volume applies, its profile's enabled
/// entries not overridden by a component and then its enabled effect
/// components, into `effects`, reusing each box that holds the same type.
fn copy_volume_effects(scene: &Scene, object: GameObject, effects: &mut VolumeEffects) {
    let profile = PostProcessProfile::of_volume(scene, object);
    let types = scene.registries().types();
    let components = scene.registries().components();
    effects.count = 0;
    let mut copy = |source: &dyn PostProcessEffect| {
        match effects.boxes.get_mut(effects.count) {
            Some(effect) if effect.uuid() == source.uuid() => effect.copy_from(source),
            Some(effect) => *effect = new_effect(&types, source),
            None => effects.boxes.push(new_effect(&types, source)),
        }
        effects.count += 1;
    };
    if let Some(profile) = profile {
        let profile = profile.read();
        for effect in profile.enabled_effects() {
            // A component overrides a profile entry before any blending.
            // Applying both would incorrectly blend a local effect twice.
            let overridden = components
                .component(effect.uuid())
                .is_some_and(|prototype| {
                    scene.is_component_enabled_dyn(object, prototype)
                        && scene
                            .read_component_dyn(object, prototype, |_| ())
                            .is_some()
                });
            if !overridden {
                copy(effect);
            }
        }
    }
    for (id, prototype) in components.components() {
        let Some(meta) = types.trait_meta::<ReflectPostProcessEffect>(*id) else {
            continue;
        };
        if !scene.is_component_enabled_dyn(object, prototype.as_ref()) {
            continue;
        }
        scene.read_component_dyn(object, prototype.as_ref(), |component| {
            if let Some(effect) = meta.get(component.as_reflect()) {
                copy(effect);
            }
        });
    }
}

/// A new box of `source`'s type, built through its reflected default,
/// holding a copy of `source`.
fn new_effect(types: &TypeRegistry, source: &dyn PostProcessEffect) -> Box<dyn PostProcessEffect> {
    let mut effect = default_effect(types, source.uuid());
    effect.copy_from(source);
    effect
}

/// A box of the registered effect type `id`, holding its default.
fn default_effect(types: &TypeRegistry, id: Uuid) -> Box<dyn PostProcessEffect> {
    let meta = types
        .trait_meta::<ReflectPostProcessEffect>(id)
        .expect("a registered effect has reflected effect metadata");
    let default = types
        .trait_meta::<ReflectDefault>(id)
        .expect("a registered effect component has a reflected default");
    meta.get_boxed(default.default())
        .expect("effect metadata and default have the same concrete type")
}

/// The post-processing settings of one view. Resolve into this same value each
/// frame: slots and sorting storage are retained after warm-up.
/// An inactive or absent effect is `None`. Tone mapping is always present, unless
/// [`Self::switch_off`] turned it off.
pub struct PostProcessSettings {
    effects: HashMap<Uuid, EffectSlot>,
    /// The contributing local volumes this frame: priority, object id, and
    /// the volume's index in [`PostProcessVolumes`] with its factor.
    local_volumes: Vec<(i32, Uuid, (usize, f32))>,
    local_ties: HashSet<i32>,
}

impl Default for PostProcessSettings {
    fn default() -> Self {
        Self::empty().with(ComponentTonemap::default())
    }
}

impl PostProcessSettings {
    pub(crate) fn empty() -> Self {
        Self {
            effects: HashMap::new(),
            local_volumes: Vec::new(),
            local_ties: HashSet::new(),
        }
    }

    /// Borrows an active effect by its component type.
    pub fn get<T: PostProcessEffect + TypeUuid>(&self) -> Option<&T> {
        self.effects
            .get(&T::type_uuid())
            .filter(|slot| slot.active)
            .and_then(|slot| slot.effect.as_any().downcast_ref())
    }

    /// Borrows an active effect by its component type, to change it for the
    /// frame. The next [`Self::resolve_into`] sets it from the volumes again.
    #[doc(hidden)]
    pub fn get_mut<T: PostProcessEffect + TypeUuid>(&mut self) -> Option<&mut T> {
        self.effects
            .get_mut(&T::type_uuid())
            .filter(|slot| slot.active)
            .and_then(|slot| slot.effect.as_any_mut().downcast_mut())
    }

    /// Adds or replaces one effect, for constructing settings outside a scene.
    pub fn with(mut self, effect: impl PostProcessEffect) -> Self {
        self.effects.insert(
            effect.uuid(),
            EffectSlot {
                active: true,
                switched_off: false,
                effect: Box::new(effect),
            },
        );
        self
    }

    /// Turns the effect `id` off until the next [`Self::resolve_into`], so that a
    /// developer can measure the view without it. An effect that is not active stays as
    /// it is.
    pub fn switch_off(&mut self, id: Uuid) {
        if let Some(slot) = self.effects.get_mut(&id).filter(|slot| slot.active) {
            slot.active = false;
            slot.switched_off = true;
        }
    }

    /// The effects that the volumes have active, in no fixed order. Those that
    /// [`Self::switch_off`] turned off are among them.
    pub fn view_effects(&self) -> impl Iterator<Item = Uuid> + '_ {
        let effects = self.effects.iter();
        effects
            .filter(|(_, slot)| slot.active || slot.switched_off)
            .map(|(id, _)| *id)
    }

    /// Drops all effect values. Call before a reload replaces a project assembly
    /// that registered effect types.
    pub fn clear(&mut self) {
        self.effects.clear();
        self.local_volumes.clear();
    }

    /// Resets active flags and resolves `volumes`' global volume followed by
    /// the local volumes around `camera_position` in ascending
    /// priority/object-id order. No intermediate effect sets are cloned. The
    /// contributing-volume buffer is warmed for all local volumes, even those
    /// currently outside the camera.
    pub fn resolve_into(
        &mut self,
        volumes: &PostProcessVolumes,
        types: &TypeRegistry,
        camera_position: &Vec3,
    ) {
        for slot in self.effects.values_mut() {
            slot.active = false;
            slot.switched_off = false;
        }
        self.apply(&ComponentTonemap::default(), types, None);
        for effect in volumes.global.iter() {
            self.apply(effect, types, None);
        }
        self.gather_local_volumes(volumes, camera_position);
        for index in 0..self.local_volumes.len() {
            let (_, _, (volume, factor)) = self.local_volumes[index];
            for effect in volumes.local()[volume].effects.iter() {
                self.apply(effect, types, Some(factor));
            }
        }
    }

    /// Resolves a fresh settings value from `scene`. Renderers resolve into
    /// theirs from the volumes the draw collection gathered.
    pub fn resolve(scene: &Scene, camera_position: &Vec3) -> Self {
        let mut settings = Self::default();
        let volumes = PostProcessVolumes::collect(scene);
        settings.resolve_into(&volumes, &scene.registries().types(), camera_position);
        settings
    }

    fn gather_local_volumes(&mut self, volumes: &PostProcessVolumes, camera_position: &Vec3) {
        self.local_volumes.clear();
        // Reserve for every volume, so entering an already-known volume does
        // not grow the scratch buffer on a later frame.
        self.local_volumes.reserve(volumes.local.len());
        for (index, local) in volumes.local().iter().enumerate() {
            let factor = local.volume.blend_factor(&local.transform, camera_position);
            if factor > 0.0 {
                self.local_volumes
                    .push((local.volume.priority, local.id, (index, factor)));
            }
        }
        if let Some(priority) = order_local_volumes(&mut self.local_volumes) {
            if self.local_ties.insert(priority) {
                crate::logging::warn_once(
                    format!("local-post-process-volume-tie:{priority}"),
                    || {
                        format!("Several local post-process volumes around the camera share priority {priority}; applying them in object id order")
                    },
                );
            }
        }
    }

    /// The contributing local volumes and their factors, in application order.
    /// This inspection helper allocates; frame resolution retains its buffer.
    pub fn local_volumes(scene: &Scene, camera_position: &Vec3) -> Vec<(GameObject, f32)> {
        let volumes = PostProcessVolumes::collect(scene);
        let mut settings = Self::default();
        settings.gather_local_volumes(&volumes, camera_position);
        settings
            .local_volumes
            .iter()
            .map(|(_, _, (index, factor))| (volumes.local()[*index].object, *factor))
            .collect()
    }

    /// The enabled global volume with highest priority, first found on a tie.
    pub fn selected_volume(scene: &Scene) -> Option<GameObject> {
        let mut query = <(Entity, &ComponentGlobalPostProcessVolume)>::query();
        let selection = select_volume(query.iter(scene.world()).map(|(entity, volume)| {
            (
                scene.is_type_enabled(
                    *entity,
                    ComponentTypeId::of::<ComponentGlobalPostProcessVolume>(),
                ),
                volume.priority,
                *entity,
            )
        }));
        if let Some(priority) = selection.tie {
            warn_global_tie(priority);
        }
        selection
            .selected
            .and_then(|entity| scene.game_object_from_entity(entity))
    }

    /// Resolves a volume's profile and enabled component overrides on their own.
    pub fn from_game_object(scene: &Scene, game_object: GameObject) -> Self {
        let mut settings = Self::default();
        let mut effects = VolumeEffects::default();
        copy_volume_effects(scene, game_object, &mut effects);
        let types = scene.registries().types();
        for effect in effects.iter() {
            settings.apply(effect, &types, None);
        }
        settings
    }

    fn apply(&mut self, source: &dyn PostProcessEffect, types: &TypeRegistry, factor: Option<f32>) {
        let slot = self
            .effects
            .entry(source.uuid())
            .or_insert_with(|| EffectSlot {
                active: false,
                switched_off: false,
                effect: default_effect(types, source.uuid()),
            });
        match factor {
            None => {
                slot.effect.copy_from(source);
                slot.active = true;
            }
            Some(factor) => {
                let factor = factor.clamp(0.0, 1.0);
                if !slot.active {
                    slot.effect.copy_from(source);
                    if !slot.effect.reset_neutral() {
                        slot.active = factor >= 0.5;
                        return;
                    }
                }
                slot.effect.blend_into(source, factor);
                slot.active = true;
            }
        }
    }
}

/// Sorts local volumes in place and returns the lowest tied priority.
pub(crate) fn order_local_volumes<T>(volumes: &mut [(i32, Uuid, T)]) -> Option<i32> {
    volumes.sort_unstable_by_key(|(priority, id, _)| (*priority, *id));
    volumes
        .windows(2)
        .find(|pair| pair[0].0 == pair[1].0)
        .map(|pair| pair[0].0)
}

impl fmt::Debug for PostProcessSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map()
            .entries(
                self.effects
                    .iter()
                    .filter(|(_, slot)| slot.active)
                    .map(|(id, slot)| (id, slot.effect.serialize())),
            )
            .finish()
    }
}

impl PartialEq for PostProcessSettings {
    fn eq(&self, other: &Self) -> bool {
        let count = |settings: &Self| settings.effects.values().filter(|slot| slot.active).count();
        count(self) == count(other)
            && self
                .effects
                .iter()
                .filter(|(_, slot)| slot.active)
                .all(|(id, slot)| {
                    other.effects.get(id).is_some_and(|other| {
                        other.active && slot.effect.serialize() == other.effect.serialize()
                    })
                })
    }
}

fn warn_global_tie(priority: i32) {
    crate::logging::warn_once(format!("post-process-volume-tie:{priority}"), || {
        format!("Several enabled global post-process volumes share priority {priority}; using the first found")
    });
}

/// The item [`select_volume`] picked, and the priority several enabled
/// volumes tied at when it had to pick the first of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct VolumeSelection<T> {
    pub selected: Option<T>,
    pub tie: Option<i32>,
}

/// Picks the enabled volume with the highest priority, or the first found
/// on a tie, from `(enabled, priority, item)` triples. `selected` is `None`
/// when no volume is enabled.
pub(crate) fn select_volume<T>(
    volumes: impl IntoIterator<Item = (bool, i32, T)>,
) -> VolumeSelection<T> {
    let mut selected: Option<(i32, T)> = None;
    let mut tie = None;
    let enabled = volumes
        .into_iter()
        .filter_map(|(enabled, priority, item)| enabled.then_some((priority, item)));
    for (priority, item) in enabled {
        match &selected {
            Some((best, _)) if priority < *best => {}
            Some((best, _)) if priority == *best => tie = Some(*best),
            _ => {
                selected = Some((priority, item));
                tie = None;
            }
        }
    }
    VolumeSelection {
        selected: selected.map(|(_, item)| item),
        tie,
    }
}

#[cfg(test)]
mod test_support;
