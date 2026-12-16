use crate::assets::mesh::Mesh;
use crate::assets::skybox::Skybox;
use crate::assets::{AssetHandle, AssetId, BackgroundLoad};
use crate::component::ComponentSkyLight;
use crate::context::ReadOnlyAssetContext;
use crate::render::asset_render_state::AssetRenderState;
use crate::scene::Scene;
use legion::{Entity, IntoQuery};

/// Lighting a view supplies itself instead of taking it from the scene: an
/// environment map for image-based lighting, and whether to draw it as the
/// sky.
#[derive(Clone)]
pub struct SceneEnvironment {
    /// The environment map that lights the scene.
    pub skybox: AssetHandle<Skybox>,
    /// Multiplier on the environment map's light, as a sky light's intensity.
    pub intensity: f32,
    /// Whether to draw the environment map behind the scene. When `false`
    /// the clear color shows where nothing is drawn.
    pub draw_sky: bool,
}

/// The sky a view draws and lights its frame with.
pub(super) struct ViewSky {
    /// The skybox drawn and lighting the scene, or `None` for no sky.
    pub(super) skybox: Option<AssetId>,
    /// Multiplier on the skybox's light.
    pub(super) intensity: f32,
    /// Whether the skybox is drawn behind the scene.
    pub(super) visible: bool,
}

/// Selects the sky of a view of `scene`: the view's own `environment` when
/// it has one, else the scene's last enabled sky light whose skybox has
/// loaded. Adds every skybox it takes, and the `cube` the sky is drawn on,
/// to `assets`.
pub(super) fn select_sky(
    scene: &Scene,
    environment: Option<&SceneEnvironment>,
    context: &ReadOnlyAssetContext,
    cube: &AssetHandle<Mesh>,
    assets: &mut AssetRenderState,
) -> ViewSky {
    let world = scene.world();
    let mut query = <(Entity, &ComponentSkyLight)>::query();
    let mut skybox = None;
    let mut sky_light_intensity = 0.0;
    // A view's own environment replaces the scene's sky lights.
    let view_environment = environment.map(|environment| {
        (
            environment.skybox.clone(),
            environment.intensity,
            environment.draw_sky,
        )
    });
    let scene_sky_lights = query
        .iter(world)
        .filter(|(entity, _)| {
            view_environment.is_none()
                && scene
                    .game_object_from_entity(**entity)
                    .is_some_and(|go| scene.is_component_enabled::<ComponentSkyLight>(go))
        })
        .map(|(_, sky_light)| sky_light);
    if let Some((skybox_ref, intensity, _)) = &view_environment {
        let skybox_id = skybox_ref.id();
        assets
            .skyboxes
            .entry(skybox_id)
            .or_insert(skybox_ref.clone());
        assets.meshes.entry(cube.id()).or_insert(cube.clone());
        skybox = Some(skybox_id);
        sky_light_intensity = intensity.max(0.0);
    }
    for c_sky_light in scene_sky_lights {
        // Decoding a large HDR skybox takes far longer than a frame, so it
        // loads in the background and the sky appears once it is ready.
        let BackgroundLoad::Loaded(skybox_ref) = c_sky_light
            .skybox
            .get_ref_in_background(&context.registries)
        else {
            continue;
        };
        let skybox_id = skybox_ref.id();
        assets
            .skyboxes
            .entry(skybox_id)
            .or_insert(skybox_ref.clone());
        assets.meshes.entry(cube.id()).or_insert(cube.clone());
        skybox = Some(skybox_id);
        sky_light_intensity = c_sky_light.intensity.max(0.0);
    }
    ViewSky {
        skybox,
        intensity: sky_light_intensity,
        visible: view_environment
            .as_ref()
            .is_none_or(|(_, _, draw_sky)| *draw_sky),
    }
}
