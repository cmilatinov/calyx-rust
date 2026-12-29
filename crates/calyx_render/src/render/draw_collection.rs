//! The draws of a scene, collected once a frame and shared by every view
//! that renders the scene in that frame. This is the only render code that
//! reads the scene: [`DrawCollection::collect`] turns it into plain data
//! (draws, lights, sky lights, the grass field, particle emitters and
//! post-process volumes) that the renderers draw from.

use crate::assets::material::{Material, MaterialBlendMode};
use crate::assets::mesh::{BoneTransform, Mesh};
use crate::assets::skybox::Skybox;
use crate::assets::texture::Texture;
use crate::assets::AssetHandle;
use crate::assets::{AssetAccess, AssetId, AssetRef, AssetRegistry, BackgroundLoad, ResolvedRefs};
use crate::component::{
    ComponentFoliage, ComponentGlobalIlluminationVolume, ComponentGrassField, ComponentMesh,
    ComponentParticleSystem, ComponentSkinnedMesh, ComponentSkyLight, ParticleRendering,
    PostProcessVolumes,
};
use crate::math::Transform;
use crate::registries::Registries;
use crate::render::asset_render_state::AssetRenderState;
use crate::render::foliage::FoliageCache;
use crate::render::gbuffer::GrassFieldUniform;
use crate::render::global_illumination::{GlobalIllumination, LightUpdates, LightVolume};
use crate::render::mesh_cache::{BuiltMesh, MeshCache};
use crate::render::terrain_cache::TerrainCache;
use crate::render::water_cache::{WaterCache, WaterLight};
use crate::render::{enabled_system, Light, ProbeGrid, SceneRendererError, Shader};
use crate::scene::{GameObject, HierarchyVisibility, Scene, SceneId};
use crate::terrain::ComponentTerrain;
use crate::water::ComponentWater;
use legion::{Entity, EntityStore, IntoQuery};
use nalgebra_glm::Mat4;
use static_batch::{is_fixed, BatchContext, Bounds, StaticBatches, BATCHED_OBJECT_ID};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

pub(crate) mod lights;
pub(crate) mod static_batch;

/// The shader whose materials merge into static batches.
const PBR_SHADER: &str = "engine/shaders/mesh/pbr";

/// One draw-list entry emitted while collecting scene meshes.
#[derive(Default)]
pub(crate) struct DrawListElement {
    pub shader_id: AssetId,
    pub mat_id: AssetId,
    pub mesh_id: AssetId,
    pub bone_transform_index: i32,
    pub object_id: u32,
    pub transform: [[f32; 4]; 4],
    pub cast_shadows: bool,
    /// Whether no view shows the draw, only shadow maps.
    pub shadow_only: bool,
    /// Whether each view picks the level of detail it draws the mesh with, or
    /// draws the most detailed one.
    pub has_lods: bool,
    /// Whether the scene's light probes see the draw: a draw of an object that
    /// does not move. Always `false` in a scene without a global illumination
    /// volume.
    pub fixed: bool,
}

/// What a draw of an asset mesh is of, which decides how much of the mesh it
/// uses.
#[derive(Clone, Copy)]
enum DrawKind {
    /// A mesh component, whose mesh each view draws at the level of detail of
    /// its size there.
    Object,
    /// A copy a foliage scatters, always drawn with the most detailed level.
    Scattered,
    /// A skinned mesh, with its index in the mesh's bone palettes.
    Skinned(i32),
}

/// An enabled sky light, which a view without an environment of its own
/// lights and draws its sky with.
#[derive(Clone)]
pub(crate) struct SkyLight {
    pub skybox: AssetRef<Skybox>,
    pub intensity: f32,
}

/// An enabled particle system, which the particle renderer draws from the
/// simulation's state for its game object.
pub(crate) struct ParticleEmitter {
    pub game_object: GameObject,
    /// The emitter's world transform.
    pub transform: Mat4,
    pub local_space: bool,
    pub rendering: ParticleRendering,
}

/// The object id of each game object the draws carry, the first at id 1;
/// 0 is no object. An object keeps its id while the collection draws the
/// same scene.
///
/// The ids are behind an [`Arc`] so a view keeps the frame's ids for its
/// picking readbacks without copying them: a new id copies the list only
/// while a view still holds the previous one.
#[derive(Default)]
pub(crate) struct ObjectIds {
    ids: Arc<Vec<Uuid>>,
    lookup: HashMap<Uuid, u32>,
}

impl ObjectIds {
    /// The object id of `game_object_id`, giving it the next one when it has
    /// none yet.
    pub fn id(&mut self, game_object_id: Uuid) -> u32 {
        if let Some(object_id) = self.lookup.get(&game_object_id) {
            return *object_id;
        }
        let ids = Arc::make_mut(&mut self.ids);
        ids.push(game_object_id);
        let object_id = ids.len() as u32;
        self.lookup.insert(game_object_id, object_id);
        object_id
    }

    /// The object id `game_object_id` has, if any.
    pub fn get(&self, game_object_id: Uuid) -> Option<u32> {
        self.lookup.get(&game_object_id).copied()
    }

    /// The game objects in object id order.
    pub fn ids(&self) -> &Arc<Vec<Uuid>> {
        &self.ids
    }

    pub fn clear(&mut self) {
        self.ids = Default::default();
        self.lookup.clear();
    }
}

/// The meshes, foliage, terrain, water and skinned meshes one scene draws, with the
/// assets they draw with, collected for one frame.
///
/// What a scene draws does not depend on the camera, so the views that render
/// the same scene in a frame, as the editor's Scene and Game views do, share
/// one collection: [`Self::collect`] it once the scene has stopped changing
/// for the frame, then hand it to each view's
/// [`SceneRenderer::render_scene_with`](crate::render::SceneRenderer::render_scene_with).
/// Each view borrows the collection for the frame and keeps only what is its
/// own: its sky, its gizmos, its post-process settings resolved at its
/// camera, and the batching of these draws into its instance lists.
///
/// The collection is the one place render code reads the scene. Besides the
/// draws it gathers the lights, the sky lights, the grass field, the
/// particle emitters and the post-process volumes as plain values, so the
/// renderers never query the scene themselves.
///
/// The collection keeps its caches (resolved asset references, foliage
/// scatter, terrain and water meshes) from one frame to the next, as a renderer
/// does, and keeps the scene's static mesh objects merged into
/// [`StaticBatches`], which it updates from the scene's changes: a frame
/// walks the batches and the few mesh objects drawn on their own, not every
/// mesh object of the scene. Object ids stay the same from frame to frame
/// while the scene does, since the batches' vertices carry them.
pub struct DrawCollection {
    asset_context: Registries,
    white_texture: AssetHandle<Texture>,
    /// The scene of the last [`Self::collect`].
    scene: Option<SceneId>,
    /// The meshes, materials, shaders and prefabs the scene's components
    /// resolved to, kept across frames while the registry holds still.
    resolved: ResolvedRefs,
    /// The shader each material drawn this frame resolved to.
    material_shaders: HashMap<AssetId, Option<AssetHandle<Shader>>>,
    /// Which objects of the scene drawn this frame are visible.
    visibility: HierarchyVisibility,
    /// The scene's static mesh objects, merged, and the mesh objects drawn
    /// on their own.
    pub(crate) static_batches: StaticBatches,
    /// The PBR shader, whose opaque materials batch and whose others blend.
    pbr_shader: Option<AssetId>,
    pub(super) foliage: FoliageCache,
    terrain: TerrainCache,
    water: WaterCache,
    /// This frame's draws, sorted by shader, material, mesh, whether they cast
    /// shadows and whether they are only shadows.
    pub(crate) draw_list: Vec<DrawListElement>,
    /// This frame's draws of alpha-blended PBR materials, in the order they
    /// were collected, which stays the same from frame to frame. Each view
    /// sorts them back to front. They are in no static batch and not in
    /// [`Self::draw_list`], so the shadow, geometry and forward passes never
    /// see them.
    pub(crate) blended_draws: Vec<DrawListElement>,
    /// Each skinned mesh's bone palettes this frame, by mesh: `num_bones`
    /// transforms per skinned instance, at the instance's
    /// `bone_transform_index` times `num_bones`.
    pub(crate) bone_palettes: HashMap<AssetId, Vec<BoneTransform>>,
    /// The world-space box around each static batch's merged mesh drawn
    /// this frame, by mesh, which each view culls the batch by.
    pub(crate) batch_bounds: HashMap<AssetId, Bounds>,
    /// The game object of each object id the draws carry.
    pub(crate) object_ids: ObjectIds,
    /// The meshes, materials, shaders and textures the draws use. It holds
    /// no skybox: the sky is each view's own.
    pub(crate) assets: AssetRenderState,
    /// The vertex and index buffers of every mesh the draws use: the asset
    /// meshes' and the static batches', terrain's and water's.
    pub(crate) meshes: MeshCache,
    /// Every enabled directional, point and spot light, in no particular
    /// order of kind.
    pub(crate) lights: Vec<Light>,
    /// The sum of the enabled ambient lights, as RGB and alpha 1.
    pub(crate) ambient_light: [f32; 4],
    /// The enabled sky lights, in scene order; the last one that has loaded
    /// lights a view.
    pub(crate) sky_lights: Vec<SkyLight>,
    /// The enabled global illumination volume, if any.
    volume: Option<LightVolume>,
    /// The light measured for [`Self::volume`].
    global_illumination: GlobalIllumination,
    /// The first enabled grass field, at time 0: each view sets its own
    /// clock.
    pub(crate) grass: GrassFieldUniform,
    /// The enabled particle systems.
    pub(crate) particles: Vec<ParticleEmitter>,
    /// The post-process volumes, which each view resolves at its camera.
    pub(crate) post_process: PostProcessVolumes,
}

impl DrawCollection {
    /// An empty collection drawing with `context`'s assets. It fails when
    /// the registry's built-in white texture, which materials fall back to,
    /// does not load.
    pub fn new(context: &Registries) -> Result<Self, SceneRendererError> {
        let white_texture = SceneRendererError::builtin(
            context.assets().white_texture(),
            AssetRegistry::WHITE_TEXTURE,
        )?;
        Ok(Self {
            asset_context: context.clone(),
            white_texture,
            scene: None,
            resolved: Default::default(),
            material_shaders: Default::default(),
            visibility: Default::default(),
            static_batches: Default::default(),
            pbr_shader: Self::pbr_shader(context),
            foliage: Default::default(),
            terrain: Default::default(),
            water: Default::default(),
            draw_list: Default::default(),
            blended_draws: Default::default(),
            bone_palettes: Default::default(),
            batch_bounds: Default::default(),
            object_ids: Default::default(),
            assets: Default::default(),
            meshes: Default::default(),
            lights: Default::default(),
            ambient_light: lights::NO_AMBIENT_LIGHT,
            sky_lights: Default::default(),
            volume: None,
            global_illumination: Default::default(),
            grass: Default::default(),
            particles: Default::default(),
            post_process: Default::default(),
        })
    }

    /// The PBR shader's id, or `None` when it does not load, in which case
    /// nothing batches.
    fn pbr_shader(context: &Registries) -> Option<AssetId> {
        context
            .assets()
            .load::<Shader>(PBR_SHADER)
            .ok()
            .map(|shader| shader.id())
    }

    /// The registry's white texture, which materials fall back to.
    pub(crate) fn white_texture(&self) -> &AssetHandle<Texture> {
        &self.white_texture
    }

    /// The scene the draws were last collected from.
    pub fn scene(&self) -> Option<SceneId> {
        self.scene
    }

    /// The light that bounces off the scene's fixed objects, once it is
    /// measured, in a scene with a global illumination volume.
    pub(crate) fn bounced_light(&self) -> Option<&ProbeGrid> {
        self.global_illumination.light()
    }

    /// Whether the views do not show the bounced light of the scene as it was
    /// collected yet, so that [`Self::collect_while_editing`] has to run again.
    pub fn measures_light(&self) -> bool {
        self.volume.is_some() && self.global_illumination.is_outdated()
    }

    /// The bone transforms `draw`, one of this collection's draws, is posed
    /// by; empty for a draw without bones.
    pub(crate) fn bone_palette(&self, draw: &DrawListElement) -> &[BoneTransform] {
        let (Ok(index), Some(palettes), Some(mesh)) = (
            usize::try_from(draw.bone_transform_index),
            self.bone_palettes.get(&draw.mesh_id),
            self.assets.mesh(draw.mesh_id),
        ) else {
            return &[];
        };
        let num_bones = mesh.read().bones.len();
        palettes
            .get(index * num_bones..(index + 1) * num_bones)
            .unwrap_or_default()
    }

    /// Collects what `scene` draws now, replacing the previous collection.
    ///
    /// The first call for a scene also measures all of its bounced light. The
    /// light then stays as it is while the scene runs.
    pub fn collect(&mut self, scene: &Scene) {
        self.collect_with(scene, LightUpdates::BeforeTheFirstFrame);
    }

    /// [`Self::collect`] for a scene that is being edited: the bounced light
    /// follows each edit over the next calls, a few probes in each. The views
    /// keep the old light until the new one is complete.
    pub fn collect_while_editing(&mut self, scene: &Scene) {
        self.collect_with(scene, LightUpdates::AfterEachEdit);
    }

    fn collect_with(&mut self, scene: &Scene, light_updates: LightUpdates) {
        if self.scene != Some(scene.id()) {
            self.object_ids.clear();
        }
        self.scene = Some(scene.id());
        self.assets.clear();
        self.meshes.begin_frame();
        self.draw_list.clear();
        self.blended_draws.clear();
        self.bone_palettes.clear();
        self.batch_bounds.clear();
        self.material_shaders.clear();
        self.visibility.clear();
        self.resolved.begin(&self.asset_context);
        self.volume = collect_volume(scene);
        {
            crate::profile_scope!("Static batches");
            self.static_batches.update(
                scene,
                &mut BatchContext {
                    registries: &self.asset_context,
                    render_context: self.asset_context.render_context(),
                    resolved: &mut self.resolved,
                    batched_shader: self.pbr_shader,
                    object_ids: &mut self.object_ids,
                },
            );
            let batches: Vec<_> = self
                .static_batches
                .batches()
                .filter_map(|(key, batch)| {
                    Some((
                        batch.mesh.clone()?,
                        batch.material.clone(),
                        key.cast_shadows,
                        batch.bounds?,
                    ))
                })
                .collect();
            for (mesh, material, cast_shadows, bounds) in batches {
                self.batch_bounds.insert(mesh.id, bounds);
                self.insert_built(
                    &mesh,
                    &material,
                    BATCHED_OBJECT_ID,
                    Mat4::identity().into(),
                    cast_shadows,
                    self.volume.is_some(),
                );
            }
        }
        {
            crate::profile_scope!("Mesh components");
            let world = scene.world();
            let individual = self.static_batches.individual().to_vec();
            for entity in individual {
                let Some(game_object) = scene.game_object_from_entity(entity) else {
                    continue;
                };
                let Ok(entry) = world.entry_ref(entity) else {
                    continue;
                };
                let Ok(c_mesh) = entry.get_component::<ComponentMesh>() else {
                    continue;
                };
                if !self.visibility.is_visible(scene, game_object)
                    || !scene.is_component_enabled::<ComponentMesh>(game_object)
                {
                    continue;
                }
                let registries = &self.asset_context;
                let Some(mesh_ref) = self.resolved.resolve(registries, &c_mesh.mesh) else {
                    continue;
                };
                let Some(mat_ref) = self.resolved.resolve(registries, &c_mesh.material) else {
                    continue;
                };
                let transform = scene.world_transform(game_object);
                let object_id = self.object_id(scene.uuid(game_object));
                self.insert(
                    &mesh_ref,
                    &mat_ref,
                    DrawKind::Object,
                    DrawListElement {
                        object_id,
                        transform: transform.matrix().into(),
                        cast_shadows: c_mesh.cast_shadows,
                        shadow_only: c_mesh.shadow_only,
                        fixed: self.is_fixed(scene, game_object),
                        ..Default::default()
                    },
                );
            }
        }
        {
            crate::profile_scope!("Lights");
            self.lights = lights::collect_lights(scene, &|_| true);
            self.ambient_light = lights::collect_ambient_light(scene);
            self.sky_lights = collect_sky_lights(scene);
        }
        {
            crate::profile_scope!("Foliage");
            self.collect_foliage(scene);
        }
        {
            crate::profile_scope!("Terrain");
            self.collect_terrain(scene);
        }
        {
            crate::profile_scope!("Water");
            self.collect_water(scene);
        }
        {
            crate::profile_scope!("Skinned meshes");
            self.collect_skinned_meshes(scene);
        }
        self.grass = GrassFieldUniform::new(first_grass_field(scene), 0.0);
        self.particles = collect_particle_emitters(scene);
        {
            crate::profile_scope!("Post-process volumes");
            self.post_process.collect_into(scene);
        }
        {
            crate::profile_scope!("Materials");
            let AssetRenderState {
                materials,
                textures,
                ..
            } = &mut self.assets;
            let registries = &self.asset_context;
            let resolved = &mut self.resolved;
            for (material_id, material) in materials.iter() {
                let mut material = material.write();
                let shader = self.material_shaders.get(material_id).cloned().flatten();
                material.follow_resolved_shader(&self.asset_context, shader.as_ref());
                material.collect_textures_with(
                    &self.asset_context,
                    textures,
                    self.white_texture.clone(),
                    |texture| resolved.resolve(registries, texture),
                );
            }
        }
        {
            crate::profile_scope!("Mesh buffers");
            let device = self.asset_context.render_context().device();
            for mesh in self.assets.meshes.values() {
                self.meshes.add_asset(device, mesh);
            }
            self.meshes.end_frame();
        }
        self.resolved.end();
        self.draw_list.sort_by_key(
            |DrawListElement {
                 shader_id,
                 mat_id,
                 mesh_id,
                 cast_shadows,
                 shadow_only,
                 ..
             }| (*shader_id, *mat_id, *mesh_id, *cast_shadows, *shadow_only),
        );
        // Taken out for the time it reads the rest of the collection.
        let mut global_illumination = std::mem::take(&mut self.global_illumination);
        global_illumination.update(
            &self.asset_context,
            self,
            self.volume,
            light_updates,
            || lights::collect_lights(scene, &|object| is_fixed(scene, object)),
        );
        self.global_illumination = global_illumination;
    }

    /// Drops every asset the collection holds, and the meshes and prefab
    /// parts of its terrain, water and foliage caches. The next collection resolves
    /// them again.
    pub fn release_assets(&mut self) {
        self.scene = None;
        self.assets.clear();
        self.meshes.clear();
        self.draw_list.clear();
        self.blended_draws.clear();
        self.bone_palettes.clear();
        self.batch_bounds.clear();
        self.object_ids.clear();
        self.lights.clear();
        self.sky_lights.clear();
        self.volume = None;
        self.global_illumination = Default::default();
        self.particles.clear();
        self.post_process.clear();
        self.material_shaders.clear();
        self.resolved = ResolvedRefs::default();
        self.static_batches.clear();
        self.foliage = FoliageCache::default();
        self.terrain = TerrainCache::default();
        self.water = WaterCache::default();
    }

    /// Drops the collected post-process effects, whose types a project
    /// assembly may define. Call it before a reload replaces the assembly; the next
    /// collection gathers them again.
    pub fn clear_post_process_volumes(&mut self) {
        self.post_process.clear();
    }

    /// Whether the light probes of the scene's volume, if it has one, see
    /// `object`.
    fn is_fixed(&self, scene: &Scene, object: GameObject) -> bool {
        self.volume.is_some() && is_fixed(scene, object)
    }

    fn collect_foliage(&mut self, scene: &Scene) {
        self.foliage.begin_frame(scene.id());
        let mut query = <(Entity, &ComponentFoliage)>::query();
        for (entity, foliage) in query.iter(scene.world()) {
            let Some(owner) = scene.game_object_from_entity(*entity) else {
                continue;
            };
            if !self.visibility.is_visible(scene, owner)
                || !scene.is_component_enabled::<ComponentFoliage>(owner)
            {
                continue;
            }
            let uuid = scene.uuid(owner);
            let instances = self.foliage.instances(uuid, foliage);
            let parts_by_prefab: Vec<Vec<_>> = foliage
                .prefabs
                .iter()
                .map(|source| {
                    let registries = &self.asset_context;
                    let Some(prefab) = self.resolved.resolve(registries, source) else {
                        return Vec::new();
                    };
                    let resolved = &mut self.resolved;
                    self.foliage
                        .parts(&prefab)
                        .iter()
                        .filter_map(|part| {
                            Some((
                                resolved.resolve(registries, &part.mesh)?,
                                resolved.resolve(registries, &part.material)?,
                                part.transform,
                                part.cast_shadows,
                                part.shadow_only,
                            ))
                        })
                        .collect()
                })
                .collect();
            let world = scene.world_transform(owner).matrix();
            let object_id = self.object_id(uuid);
            let fixed = self.is_fixed(scene, owner);
            for instance in instances.iter() {
                let placement = world * instance.transform;
                for (mesh, material, transform, cast_shadows, shadow_only) in
                    &parts_by_prefab[instance.prefab]
                {
                    self.insert(
                        mesh,
                        material,
                        DrawKind::Scattered,
                        DrawListElement {
                            object_id,
                            transform: (placement * transform).into(),
                            cast_shadows: foliage.cast_shadows && *cast_shadows,
                            shadow_only: *shadow_only,
                            fixed,
                            ..Default::default()
                        },
                    );
                }
            }
        }
        self.foliage.end_frame();
    }

    /// Adds every visible, enabled terrain, through the ordinary mesh
    /// batches.
    fn collect_terrain(&mut self, scene: &Scene) {
        self.terrain.begin_frame();
        let mut query = <(Entity, &ComponentTerrain)>::query();
        for (entity, terrain) in query.iter(scene.world()) {
            let Some(owner) = scene.game_object_from_entity(*entity) else {
                continue;
            };
            if !self.visibility.is_visible(scene, owner)
                || !scene.is_component_enabled::<ComponentTerrain>(owner)
            {
                continue;
            }
            let registries = &self.asset_context;
            let heightfield = self
                .resolved
                .resolve(registries, &terrain.heightmap)
                .and_then(|heightmap| heightmap.read().heightfield());
            let (Some(heightfield), Some(material)) = (
                heightfield,
                self.resolved.resolve(registries, &terrain.material),
            ) else {
                continue;
            };
            let uuid = scene.uuid(owner);
            let Some(mesh) = self.terrain.mesh(
                self.asset_context.render_context(),
                uuid,
                terrain,
                &heightfield,
            ) else {
                continue;
            };
            let transform = scene.world_transform(owner).matrix().into();
            let object_id = self.object_id(uuid);
            let fixed = self.is_fixed(scene, owner);
            self.insert_built(
                &mesh,
                &material,
                object_id,
                transform,
                terrain.cast_shadows,
                fixed,
            );
        }
        self.terrain.end_frame();
    }

    /// Adds every visible, enabled water, through the ordinary mesh
    /// batches, with the material its cache fills from the component, and
    /// its banks with their material. Water casts no shadows; banks do.
    fn collect_water(&mut self, scene: &Scene) {
        self.water.begin_frame(&self.asset_context, scene);
        let light = WaterLight::of_lights(&self.lights);
        let mut query = <(Entity, &ComponentWater)>::query();
        for (entity, water) in query.iter(scene.world()) {
            let Some(owner) = scene.game_object_from_entity(*entity) else {
                continue;
            };
            if !self.visibility.is_visible(scene, owner)
                || !scene.is_component_enabled::<ComponentWater>(owner)
            {
                continue;
            }
            let uuid = scene.uuid(owner);
            let Some(draw) = self.water.draw(
                &self.asset_context,
                scene,
                owner,
                uuid,
                water,
                light.as_ref(),
            ) else {
                continue;
            };
            let transform: [[f32; 4]; 4] = scene.world_transform(owner).matrix().into();
            let object_id = self.object_id(uuid);
            let fixed = self.is_fixed(scene, owner);
            self.insert_built(
                &draw.mesh,
                &draw.material,
                object_id,
                transform,
                false,
                fixed,
            );
            let registries = &self.asset_context;
            if let (Some(banks), Some(material)) = (
                draw.banks,
                self.resolved.resolve(registries, &water.bank_material),
            ) {
                self.insert_built(&banks, &material, object_id, transform, true, fixed);
            }
        }
        self.water.end_frame();
    }

    /// Adds every visible, enabled skinned mesh, filling its entry of
    /// `bone_palettes` with its instances' bone transforms.
    fn collect_skinned_meshes(&mut self, scene: &Scene) {
        let mut rest_poses: HashMap<GameObject, HashMap<String, Mat4>> = HashMap::new();
        let no_bones = HashMap::new();
        let mut rest_palette = Vec::new();
        let mut query = <(Entity, &ComponentSkinnedMesh)>::query();
        for (entity, c_skinned_mesh) in query.iter(scene.world()) {
            let Some(game_object) = scene.game_object_from_entity(*entity) else {
                continue;
            };
            if !self.visibility.is_visible(scene, game_object)
                || !scene.is_component_enabled::<ComponentSkinnedMesh>(game_object)
            {
                continue;
            }
            let registries = &self.asset_context;
            let Some(mesh_ref) = self.resolved.resolve(registries, &c_skinned_mesh.mesh) else {
                continue;
            };
            let Some(mat_ref) = self.resolved.resolve(registries, &c_skinned_mesh.material) else {
                continue;
            };
            let mesh_id = mesh_ref.id();
            let transform = skinned_mesh_world_transform(scene, game_object, c_skinned_mesh);
            let bone_transform_index;
            {
                let mesh = mesh_ref.read();
                let palettes = self.bone_palettes.entry(mesh_id).or_default();
                let num_bones = mesh.bones.len();
                let Some(index) = skinning_instance_index(palettes.len(), num_bones) else {
                    crate::logging::warn_once(format!("boneless-skinned-mesh:{mesh_id}"), || {
                        format!("Skinned mesh {mesh_id} has no bones; skipping skinning upload")
                    });
                    continue;
                };
                bone_transform_index = index;
                // Each instance takes exactly `num_bones` slots, so the next instance's index
                // holds. A palette the animator has not filled, as in edit mode, draws the rest
                // pose the bone objects hold instead of collapsing every vertex.
                if c_skinned_mesh.bone_transforms.len() >= num_bones {
                    palettes.extend_from_slice(&c_skinned_mesh.bone_transforms[..num_bones]);
                } else {
                    let bones = c_skinned_mesh
                        .root_bone
                        .game_object(scene)
                        .map(|root| {
                            &*rest_poses
                                .entry(root)
                                .or_insert_with(|| ComponentSkinnedMesh::bone_poses(scene, root))
                        })
                        .unwrap_or(&no_bones);
                    ComponentSkinnedMesh::skinning_palette(&mesh, bones, &mut rest_palette);
                    palettes.extend_from_slice(&rest_palette);
                }
            }
            let object_id = self.object_id(scene.uuid(game_object));
            self.insert(
                &mesh_ref,
                &mat_ref,
                DrawKind::Skinned(bone_transform_index as i32),
                DrawListElement {
                    object_id,
                    transform: transform.matrix().into(),
                    cast_shadows: c_skinned_mesh.cast_shadows,
                    shadow_only: c_skinned_mesh.shadow_only,
                    ..Default::default()
                },
            );
        }
    }

    /// The object id of the game object `game_object_id`, which it keeps
    /// while the collection draws the same scene.
    fn object_id(&mut self, game_object_id: Uuid) -> u32 {
        self.object_ids.id(game_object_id)
    }

    /// Draws the asset mesh `mesh_ref` with `mat_ref`, as `draw` says.
    fn insert(
        &mut self,
        mesh_ref: &AssetHandle<Mesh>,
        mat_ref: &AssetHandle<Material>,
        kind: DrawKind,
        draw: DrawListElement,
    ) {
        let (has_lods, fixed) = {
            let mesh = mesh_ref.read();
            (
                matches!(kind, DrawKind::Object) && mesh.lods.is_some(),
                draw.fixed && mesh.bones.is_empty(),
            )
        };
        let added = self.insert_draw(
            mat_ref,
            DrawListElement {
                mesh_id: mesh_ref.id(),
                bone_transform_index: match kind {
                    DrawKind::Skinned(index) => index,
                    DrawKind::Object | DrawKind::Scattered => -1,
                },
                has_lods,
                fixed,
                ..draw
            },
        );
        if added {
            self.assets
                .meshes
                .entry(mesh_ref.id())
                .or_insert_with(|| mesh_ref.clone());
        }
    }

    /// Draws `mesh`, which the renderer built, with `mat_ref`.
    fn insert_built(
        &mut self,
        mesh: &BuiltMesh,
        mat_ref: &AssetHandle<Material>,
        object_id: u32,
        transform: [[f32; 4]; 4],
        cast_shadows: bool,
        fixed: bool,
    ) {
        let added = self.insert_draw(
            mat_ref,
            DrawListElement {
                mesh_id: mesh.id,
                bone_transform_index: -1,
                object_id,
                transform,
                cast_shadows,
                fixed,
                ..Default::default()
            },
        );
        if added {
            self.meshes.add_built(mesh);
        }
    }

    /// Adds `draw` with `mat_ref` and its shader, holding both, or nothing when
    /// the shader does not resolve or the draw would show nowhere: a blended
    /// draw casts no shadow. Returns whether it added the draw.
    fn insert_draw(&mut self, mat_ref: &AssetHandle<Material>, draw: DrawListElement) -> bool {
        let registries = &self.asset_context;
        let resolved = &mut self.resolved;
        let Some(shader_ref) = self
            .material_shaders
            .entry(mat_ref.id())
            .or_insert_with(|| {
                let shader_id = mat_ref.read().shader.id();
                resolved.resolve_id(registries, shader_id)
            })
            .clone()
        else {
            return false;
        };
        let blends = self.pbr_shader == Some(shader_ref.id())
            && mat_ref.read().blend_mode() == MaterialBlendMode::Alpha;
        if blends && draw.shadow_only {
            return false;
        }
        let draws = if blends {
            &mut self.blended_draws
        } else {
            &mut self.draw_list
        };
        draws.push(DrawListElement {
            shader_id: shader_ref.id(),
            mat_id: mat_ref.id(),
            ..draw
        });
        self.assets
            .materials
            .entry(mat_ref.id())
            .or_insert_with(|| mat_ref.clone());
        self.assets
            .shaders
            .entry(shader_ref.id())
            .or_insert(shader_ref);
        true
    }
}

/// Waits until the skies that light `scene` have loaded or failed to, so the
/// next view drawn shows them.
pub fn wait_for_skies(scene: &Scene, context: &Registries) {
    for sky_light in collect_sky_lights(scene) {
        while let BackgroundLoad::Loading = sky_light.skybox.get_ref_in_background(context) {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// The enabled sky lights of `scene`, in scene order.
fn collect_sky_lights(scene: &Scene) -> Vec<SkyLight> {
    let mut query = <(Entity, &ComponentSkyLight)>::query();
    query
        .iter(scene.world())
        .filter(|(entity, _)| {
            scene
                .game_object_from_entity(**entity)
                .is_some_and(|go| scene.is_component_enabled::<ComponentSkyLight>(go))
        })
        .map(|(_, sky_light)| SkyLight {
            skybox: sky_light.skybox.clone(),
            intensity: sky_light.intensity,
        })
        .collect()
}

/// The first enabled global illumination volume of `scene`, if any. Warns of a
/// second one.
fn collect_volume(scene: &Scene) -> Option<LightVolume> {
    let mut query = <(Entity, &ComponentGlobalIlluminationVolume)>::query();
    let mut volumes = query
        .iter(scene.world())
        .filter_map(|(entity, volume)| Some((scene.game_object_from_entity(*entity)?, volume)))
        .filter(|(object, _)| {
            scene.is_component_enabled::<ComponentGlobalIlluminationVolume>(*object)
        });
    let (object, volume) = volumes.next()?;
    if let Some((second, _)) = volumes.next() {
        let second = scene.uuid(second);
        crate::logging::warn_once(format!("second-light-volume:{second}"), || {
            format!(
                "The scene has more than one global illumination volume; the one on {second} is \
                 not used"
            )
        });
    }
    Some(LightVolume::new(
        scene.uuid(object),
        volume,
        scene.world_transform(object).position,
    ))
}

/// The first enabled grass field of `scene`, if any.
pub(crate) fn first_grass_field(scene: &Scene) -> Option<&ComponentGrassField> {
    let mut query = <(Entity, &ComponentGrassField)>::query();
    query
        .iter(scene.world())
        .filter_map(|(entity, field)| Some((scene.game_object_from_entity(*entity)?, field)))
        .find(|(object, _)| scene.is_component_enabled::<ComponentGrassField>(*object))
        .map(|(_, field)| field)
}

/// The enabled particle systems of `scene`, with their emitters' world
/// transforms.
fn collect_particle_emitters(scene: &Scene) -> Vec<ParticleEmitter> {
    let mut query = <(Entity, &ComponentParticleSystem)>::query();
    query
        .iter(scene.world())
        .filter_map(|(entity, system)| {
            let game_object = enabled_system(scene, *entity)?;
            Some(ParticleEmitter {
                game_object,
                transform: scene.world_transform(game_object).matrix(),
                local_space: system.local_space,
                rendering: system.rendering.clone(),
            })
        })
        .collect()
}

/// Instance index of the next skinned draw in a mesh's shared bone buffer, or `None` for a mesh without bones.
pub(crate) fn skinning_instance_index(
    uploaded_bone_transforms: usize,
    num_bones: usize,
) -> Option<usize> {
    uploaded_bone_transforms.checked_div(num_bones)
}

/// World transform that places a skinned mesh, as [`ComponentSkinnedMesh::world_transform`] says.
pub(crate) fn skinned_mesh_world_transform(
    scene: &Scene,
    game_object: GameObject,
    skinned_mesh: &ComponentSkinnedMesh,
) -> Transform {
    skinned_mesh.world_transform(scene, game_object)
}
