//! Static scenery merged into a few meshes, kept from frame to frame and
//! updated from the scene's changes.
//!
//! A scene such as the tank arena draws over a thousand mesh objects that
//! never move. Drawing each as its own instance makes every frame pay for
//! each one: collecting it, batching its instance and binding its mesh in
//! every pass. [`StaticBatches`] merges the static ones that share a
//! material, per spatial chunk, into one mesh each, in world space, so a
//! frame draws a few dozen batches instead, and follows the scene's
//! [`ChangeJournal`](crate::scene) to keep the batches current: an object
//! that moves, is edited, hidden, disabled or deleted leaves its batch,
//! which is merged again without it, and is drawn on its own from then on.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use legion::storage::ComponentTypeId;
use legion::{Entity, IntoQuery};
use nalgebra_glm::{vec2, vec4, Mat4, Vec2, Vec3};

use super::ObjectIds;
use crate::assets::material::{Material, MaterialBlendMode};
use crate::assets::mesh::{GeometrySignature, Mesh};
use crate::assets::AssetHandle;
use crate::assets::{AssetAccess, AssetId, ResolvedRefs};
use crate::component::{
    ComponentID, ComponentMesh, ComponentRigidBody, ComponentTransform, RigidBodyType,
};
use crate::registries::Registries;
use crate::render::mesh_cache::BuiltMesh;
use crate::render::RenderContext;
use crate::scene::{GameObject, HierarchyVisibility, Scene, SceneId};

/// The object id a batch's one instance carries: its vertices carry each
/// merged object's own id instead, which the object id pass reads.
pub(crate) const BATCHED_OBJECT_ID: u32 = u32::MAX;

/// The side, in metres, of the square chunks of the XZ plane that static
/// objects batch by, so one batch covers one area of the scene. Chunk
/// `[0, 0]` is centred on the origin, so a small scene around it, as most
/// are, falls in one.
pub(crate) const CHUNK_SIZE: f32 = 32.0;

/// A world-space axis-aligned box, its least and greatest corners.
pub(crate) type Bounds = [Vec3; 2];

/// The objects where a mesh may draw differently after the journal's
/// `changes`: an object whose mesh changed, and every object under one
/// whose transform, rigid body or id, which holds its visibility, changed or
/// which left the scene.
pub(crate) fn touched_mesh_objects(
    scene: &Scene,
    changes: impl Iterator<Item = (Entity, ComponentTypeId)>,
) -> Vec<Entity> {
    let transform = ComponentTypeId::of::<ComponentTransform>();
    let id = ComponentTypeId::of::<ComponentID>();
    let body = ComponentTypeId::of::<ComponentRigidBody>();
    let mesh = ComponentTypeId::of::<ComponentMesh>();
    let mut seen = HashSet::new();
    let mut touched = Vec::new();
    let mut touch = |entity: Entity| {
        if seen.insert(entity) {
            touched.push(entity);
        }
    };
    for (entity, component) in changes {
        if component == mesh {
            touch(entity);
        } else if [transform, body, id].contains(&component) {
            match scene.game_object_from_entity(entity) {
                Some(game_object) => {
                    for object in scene.descendants(game_object) {
                        touch(object.entity());
                    }
                }
                None => touch(entity),
            }
        }
    }
    touched
}

/// Whether the box `bounds` lies wholly outside the view of `clip_from_world`,
/// a camera's projection times its view: past one of the four side planes of
/// its frustum. A box that may show is never outside, so culling by it never
/// drops anything the view would draw.
pub(crate) fn outside_view(clip_from_world: &Mat4, [least, greatest]: &Bounds) -> bool {
    let corners = (0..8).map(|corner: u32| {
        let pick = |bit: u32, axis: usize| {
            if corner & (1 << bit) == 0 {
                least[axis]
            } else {
                greatest[axis]
            }
        };
        clip_from_world * vec4(pick(0, 0), pick(1, 1), pick(2, 2), 1.0)
    });
    let mut outside = [true; 4];
    for clip in corners {
        outside[0] &= clip.x < -clip.w;
        outside[1] &= clip.x > clip.w;
        outside[2] &= clip.y < -clip.w;
        outside[3] &= clip.y > clip.w;
    }
    outside.contains(&true)
}

/// What one static batch merges: the objects of one chunk that draw with one
/// material and all cast shadows or all do not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct BatchKey {
    pub material: AssetId,
    pub cast_shadows: bool,
    pub chunk: [i32; 2],
}

/// The chunk of the XZ plane `transform`'s origin lies in.
pub(crate) fn chunk_of(transform: &[[f32; 4]; 4]) -> [i32; 2] {
    let [x, _, z, _] = transform[3];
    [x, z].map(|along| (along / CHUNK_SIZE + 0.5).floor() as i32)
}

/// Everything about a mesh object that decides how it draws.
#[derive(Clone, Debug, PartialEq)]
struct DrawInputs {
    mesh: AssetId,
    material: AssetId,
    cast_shadows: bool,
    shadow_only: bool,
    transform: [[f32; 4]; 4],
}

/// An object merged into a batch.
struct Member {
    key: BatchKey,
    inputs: DrawInputs,
    mesh: AssetHandle<Mesh>,
    geometry: GeometrySignature,
    object_id: u32,
}

/// One merged mesh and the objects it merges.
pub(crate) struct Batch {
    pub material: AssetHandle<Material>,
    /// The merged mesh, in world space, made again whenever a member leaves
    /// or its geometry changes.
    pub mesh: Option<BuiltMesh>,
    /// The world-space box around the merged mesh, which a view culls the
    /// batch by.
    pub bounds: Option<Bounds>,
    /// The members, in the order they merge.
    members: Vec<Entity>,
    /// The sum of the members' [`draw_hash`]es.
    content: u64,
    dirty: bool,
}

/// A hash of a draw, the same whether it is merged into a batch or not.
pub(crate) fn draw_hash(
    mesh: AssetId,
    material: AssetId,
    cast_shadows: bool,
    shadow_only: bool,
    transform: &[[f32; 4]; 4],
) -> u64 {
    let mut hasher = DefaultHasher::new();
    (mesh, material, cast_shadows, shadow_only).hash(&mut hasher);
    transform
        .map(|column| column.map(f32::to_bits))
        .hash(&mut hasher);
    hasher.finish()
}

impl Batch {
    /// The sum of the [`draw_hash`]es of the draws the batch merges.
    pub fn content(&self) -> u64 {
        self.content
    }
}

/// What [`StaticBatches::update`] reads and resolves through.
pub(crate) struct BatchContext<'a> {
    pub registries: &'a Registries,
    pub render_context: &'a RenderContext,
    pub resolved: &'a mut ResolvedRefs,
    /// The only shader whose materials batch: the PBR shader, whose opaque
    /// materials the G-buffer pass draws, so merging their draws changes no
    /// blending order.
    pub batched_shader: Option<AssetId>,
    pub object_ids: &'a mut ObjectIds,
}

/// A scene's static mesh objects merged into batches, and the mesh objects
/// drawn one by one: those that moved, or changed in any way that changes
/// how they draw, since the batches were made, the ones made since, and the
/// ones that cannot batch.
///
/// An object batches when it is visible, its mesh is enabled and shows not
/// only as a shadow, its material uses the PBR shader and is not alpha blended, its mesh has no bones, one level of
/// detail and no fourth UV channel, which batches carry object ids in, and neither it nor an
/// ancestor has a rigid body other than a fixed one. Moving objects, such as
/// tanks, therefore draw on their own from the start. An object that leaves
/// a batch never joins one again until the batches are made again, which
/// happens for another scene, or when the scene's journal no longer holds
/// every change since the last update.
#[derive(Default)]
pub(crate) struct StaticBatches {
    scene: Option<SceneId>,
    cursor: u64,
    epoch: Option<u64>,
    members: HashMap<Entity, Member>,
    individual: Vec<Entity>,
    individual_set: HashSet<Entity>,
    batches: BTreeMap<BatchKey, Batch>,
    /// The world transform each object and mesh that left its batch in the
    /// last [`Self::update`] was merged with.
    left: HashMap<(u32, AssetId), [[f32; 4]; 4]>,
    /// How many batches were merged since the collection was made.
    merges: usize,
}

impl StaticBatches {
    /// Brings the batches up to date with `scene`, making them from scratch
    /// for a scene other than the last one. Returns `true` when it made them
    /// from scratch.
    pub fn update(&mut self, scene: &Scene, context: &mut BatchContext) -> bool {
        self.left.clear();
        let epoch = context.registries.assets().change_epoch();
        let journal = scene.change_journal();
        let changed = (self.scene == Some(scene.id()))
            .then(|| journal.since(self.cursor))
            .flatten()
            .map(|changes| touched_mesh_objects(scene, changes));
        let rebuilt = changed.is_none();
        match changed {
            None => self.rebuild(scene, context),
            Some(touched) => {
                for entity in touched {
                    self.refresh(scene, entity, context);
                }
                if self.epoch != Some(epoch) {
                    self.revalidate(context);
                }
            }
        }
        self.remove_blended();
        self.scene = Some(scene.id());
        self.cursor = journal.end();
        self.epoch = Some(epoch);
        self.merge_dirty(context.render_context);
        if rebuilt {
            log::debug!(
                "Merged {} static mesh objects into {} batches; {} mesh objects draw on their own",
                self.members.len(),
                self.batches.len(),
                self.individual.len()
            );
        }
        rebuilt
    }

    /// The batches, by key.
    pub fn batches(&self) -> impl Iterator<Item = (&BatchKey, &Batch)> {
        self.batches.iter()
    }

    /// The mesh objects drawn one by one, in the order they joined.
    pub fn individual(&self) -> &[Entity] {
        &self.individual
    }

    /// The world transform the object `object_id` was merged with, drawing
    /// `mesh_id`, when it left its batch in the last [`Self::update`].
    pub fn left(&self, object_id: u32, mesh_id: AssetId) -> Option<[[f32; 4]; 4]> {
        self.left.get(&(object_id, mesh_id)).copied()
    }

    /// Whether `entity` is merged into a batch.
    #[cfg(test)]
    pub fn is_batched(&self, entity: Entity) -> bool {
        self.members.contains_key(&entity)
    }

    /// The key of the batch `entity` is merged into.
    #[cfg(test)]
    pub fn batch_of(&self, entity: Entity) -> Option<BatchKey> {
        self.members.get(&entity).map(|member| member.key)
    }

    /// How many batches were merged since the collection was made.
    #[cfg(test)]
    pub fn merges(&self) -> usize {
        self.merges
    }

    /// Forgets everything, so the next update makes the batches from scratch.
    pub fn clear(&mut self) {
        *self = Self {
            merges: self.merges,
            ..Default::default()
        };
    }

    /// Takes `entity` out of its batch when it no longer draws as it was
    /// merged or can move now, and draws it on its own from then on if it still has a mesh.
    fn refresh(&mut self, scene: &Scene, entity: Entity, context: &mut BatchContext) {
        let game_object = scene.game_object_from_entity(entity);
        if let Some(member) = self.members.get(&entity) {
            let fixed = game_object.filter(|object| is_fixed(scene, *object));
            let inputs = fixed.and_then(|game_object| {
                let mut visibility = HierarchyVisibility::default();
                draw_inputs(scene, game_object, &mut visibility, context)
                    .map(|(inputs, _, _)| inputs)
            });
            if inputs.as_ref() == Some(&member.inputs) {
                return;
            }
            self.remove_member(entity);
        }
        let has_mesh = game_object.is_some_and(|game_object| {
            scene
                .read_component::<ComponentMesh, _, _>(game_object, |_| ())
                .is_some()
        });
        if has_mesh {
            if self.individual_set.insert(entity) {
                self.individual.push(entity);
            }
        } else if self.individual_set.remove(&entity) {
            self.individual.retain(|other| *other != entity);
        }
    }

    /// After the registry changed: checks that every member's mesh and every
    /// batch's material still resolve to what was merged. A member whose
    /// asset no longer resolves, or whose reloaded mesh has several levels of
    /// detail, draws on its own; a batch whose member's
    /// geometry was reloaded merges again.
    fn revalidate(&mut self, context: &mut BatchContext) {
        let registries = context.registries;
        let mut lost = Vec::new();
        for (entity, member) in &mut self.members {
            let mesh = context
                .resolved
                .resolve_id::<Mesh>(registries, member.inputs.mesh);
            let material = context
                .resolved
                .resolve_id::<Material>(registries, member.inputs.material);
            let batch = self
                .batches
                .get_mut(&member.key)
                .expect("a member's batch exists");
            let (Some(mesh), Some(material)) = (mesh, material) else {
                lost.push(*entity);
                continue;
            };
            if material.ptr_id() != batch.material.ptr_id() || mesh.read().lods.is_some() {
                lost.push(*entity);
                continue;
            }
            let geometry = GeometrySignature::of(&mesh.read());
            if mesh.ptr_id() != member.mesh.ptr_id() || geometry != member.geometry {
                member.mesh = mesh;
                member.geometry = geometry;
                batch.dirty = true;
            }
        }
        for entity in lost {
            self.remove_member(entity);
            if self.individual_set.insert(entity) {
                self.individual.push(entity);
            }
        }
    }

    /// Takes the members out of every batch whose material became alpha
    /// blended: blended meshes sort one by one, so they draw on their own.
    /// Game code changes a material without the scene or the registry
    /// changing, so this looks at each batch's material every frame.
    fn remove_blended(&mut self) {
        let blended: Vec<Entity> = self
            .batches
            .values()
            .filter(|batch| batch.material.read().blend_mode() == MaterialBlendMode::Alpha)
            .flat_map(|batch| batch.members.iter().copied())
            .collect();
        for entity in blended {
            self.remove_member(entity);
            if self.individual_set.insert(entity) {
                self.individual.push(entity);
            }
        }
    }

    /// Makes the batches from scratch from every mesh object of `scene`.
    fn rebuild(&mut self, scene: &Scene, context: &mut BatchContext) {
        self.clear();
        let mut visibility = HierarchyVisibility::default();
        let mut query = <(Entity, &ComponentMesh)>::query();
        let entities: Vec<Entity> = query
            .iter(scene.world())
            .map(|(entity, _)| *entity)
            .collect();
        for entity in entities {
            let Some(game_object) = scene.game_object_from_entity(entity) else {
                continue;
            };
            match batchable(scene, game_object, &mut visibility, context) {
                Some((inputs, mesh, material)) => {
                    self.add_member(scene, game_object, inputs, mesh, material, context)
                }
                None => {
                    if self.individual_set.insert(entity) {
                        self.individual.push(entity);
                    }
                }
            }
        }
    }

    fn add_member(
        &mut self,
        scene: &Scene,
        game_object: GameObject,
        inputs: DrawInputs,
        mesh: AssetHandle<Mesh>,
        material: AssetHandle<Material>,
        context: &mut BatchContext,
    ) {
        let key = BatchKey {
            material: inputs.material,
            cast_shadows: inputs.cast_shadows,
            chunk: chunk_of(&inputs.transform),
        };
        let object_id = context.object_ids.id(scene.uuid(game_object));
        let geometry = GeometrySignature::of(&mesh.read());
        let batch = self.batches.entry(key).or_insert_with(|| Batch {
            material,
            mesh: None,
            bounds: None,
            members: Vec::new(),
            content: 0,
            dirty: true,
        });
        batch.members.push(game_object.entity());
        batch.dirty = true;
        self.members.insert(
            game_object.entity(),
            Member {
                key,
                inputs,
                mesh,
                geometry,
                object_id,
            },
        );
    }

    fn remove_member(&mut self, entity: Entity) {
        let Some(member) = self.members.remove(&entity) else {
            return;
        };
        self.left.insert(
            (member.object_id, member.inputs.mesh),
            member.inputs.transform,
        );
        if let Some(batch) = self.batches.get_mut(&member.key) {
            batch.members.retain(|other| *other != entity);
            batch.dirty = true;
        }
    }

    /// Merges every batch whose members changed again, and drops the ones
    /// left empty.
    fn merge_dirty(&mut self, render_context: &RenderContext) {
        self.batches.retain(|_, batch| !batch.members.is_empty());
        for batch in self.batches.values_mut().filter(|batch| batch.dirty) {
            let merged = merge(&self.members, &batch.members);
            batch.bounds = merged.vertices.iter().fold(None, |bounds, vertex| {
                let [least, greatest] = bounds.unwrap_or([*vertex, *vertex]);
                Some([least.inf(vertex), greatest.sup(vertex)])
            });
            batch.mesh = Some(BuiltMesh::new(render_context.device(), &merged));
            batch.content = batch
                .members
                .iter()
                .map(|member| {
                    let inputs = &self.members[member].inputs;
                    draw_hash(
                        inputs.mesh,
                        inputs.material,
                        inputs.cast_shadows,
                        inputs.shadow_only,
                        &inputs.transform,
                    )
                })
                .fold(0, u64::wrapping_add);
            batch.dirty = false;
            self.merges += 1;
        }
    }

    /// The merged geometry of the batch `key`, as its mesh was built from.
    #[cfg(test)]
    pub fn merged_geometry(&self, key: BatchKey) -> Mesh {
        merge(&self.members, &self.batches[&key].members)
    }
}

/// The world-space mesh merging `members`, in order.
fn merge(all: &HashMap<Entity, Member>, members: &[Entity]) -> Mesh {
    let mut merged = Mesh::new();
    for entity in members {
        let member = &all[entity];
        append_transformed(
            &mut merged,
            &member.mesh.read(),
            &Mat4::from(member.inputs.transform),
            member.object_id,
        );
    }
    merged
}

/// How `game_object` draws now, with its mesh and material, or `None` when
/// it draws nothing: it is hidden, its mesh is disabled or missing, or an
/// asset does not resolve.
fn draw_inputs(
    scene: &Scene,
    game_object: GameObject,
    visibility: &mut HierarchyVisibility,
    context: &mut BatchContext,
) -> Option<(DrawInputs, AssetHandle<Mesh>, AssetHandle<Material>)> {
    if !visibility.is_visible(scene, game_object)
        || !scene.is_component_enabled::<ComponentMesh>(game_object)
    {
        return None;
    }
    let (mesh, material, cast_shadows, shadow_only) =
        scene.read_component::<ComponentMesh, _, _>(game_object, |c_mesh| {
            (
                c_mesh.mesh.id(),
                c_mesh.material.id(),
                c_mesh.cast_shadows,
                c_mesh.shadow_only,
            )
        })?;
    let registries = context.registries;
    let mesh_ref = context.resolved.resolve_id::<Mesh>(registries, mesh)?;
    let material_ref = context
        .resolved
        .resolve_id::<Material>(registries, material)?;
    let inputs = DrawInputs {
        mesh,
        material,
        cast_shadows,
        shadow_only,
        transform: scene.world_transform(game_object).matrix().into(),
    };
    Some((inputs, mesh_ref, material_ref))
}

/// Whether `game_object` stays where it is as far as the draws know: neither
/// it nor an ancestor has a rigid body other than a fixed one.
/// A disabled body still counts as one: it is only resting.
pub(crate) fn is_fixed(scene: &Scene, game_object: GameObject) -> bool {
    let moves = |object: GameObject| {
        scene
            .read_component::<ComponentRigidBody, _, _>(object, |body| {
                body.ty != RigidBodyType::Fixed
            })
            .unwrap_or(false)
    };
    !moves(game_object) && !scene.ancestors(game_object).any(moves)
}

/// How `game_object` draws, when it can merge into a static batch.
fn batchable(
    scene: &Scene,
    game_object: GameObject,
    visibility: &mut HierarchyVisibility,
    context: &mut BatchContext,
) -> Option<(DrawInputs, AssetHandle<Mesh>, AssetHandle<Material>)> {
    let batched_shader = context.batched_shader?;
    if !is_fixed(scene, game_object) {
        return None;
    }
    let (inputs, mesh, material) = draw_inputs(scene, game_object, visibility, context)?;
    if inputs.shadow_only {
        return None;
    }
    {
        let material = material.read();
        if material.shader.id() != batched_shader
            || material.blend_mode() == MaterialBlendMode::Alpha
        {
            return None;
        }
    }
    {
        let mesh = mesh.read();
        if !mesh.bones.is_empty()
            || mesh.lods.is_some()
            || mesh.indices.is_empty()
            || mesh.uvs[3].iter().any(|uv| *uv != Vec2::zeros())
        {
            return None;
        }
    }
    Some((inputs, mesh, material))
}

/// Appends `source`'s geometry to `merged`, placed by `transform` as the
/// mesh shaders place an instance: positions by the whole transform, normals
/// and tangents by it as directions, not normalized, so the merged vertices
/// shade as the instance did. Each vertex's fourth UV channel carries
/// `object_id`.
fn append_transformed(merged: &mut Mesh, source: &Mesh, transform: &Mat4, object_id: u32) {
    let base = merged.vertices.len() as u32;
    let object_uv = vec2(object_id as f32, 0.0);
    for (index, position) in source.vertices.iter().enumerate() {
        let world = transform * vec4(position.x, position.y, position.z, 1.0);
        merged.vertices.push(world.xyz());
        let normal = source.normals.get(index).copied().unwrap_or(Vec3::zeros());
        merged
            .normals
            .push((transform * vec4(normal.x, normal.y, normal.z, 0.0)).xyz());
        let tangent = source
            .tangents
            .get(index)
            .copied()
            .unwrap_or(Mesh::DEFAULT_TANGENT);
        let direction = transform * vec4(tangent.x, tangent.y, tangent.z, 0.0);
        merged
            .tangents
            .push(vec4(direction.x, direction.y, direction.z, tangent.w));
        for channel in 0..3 {
            let uv = source.uvs[channel]
                .get(index)
                .copied()
                .unwrap_or(Vec2::zeros());
            merged.uvs[channel].push(uv);
        }
        merged.uvs[3].push(object_uv);
    }
    merged
        .indices
        .extend(source.indices.iter().map(|index| index + base));
}

#[cfg(test)]
mod tests;
