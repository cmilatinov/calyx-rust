//! The scene's enabled lights, gathered as [`Light`] values for the light
//! manager to pack and upload.

use crate::component::{
    ComponentAmbientLight, ComponentDirectionalLight, ComponentPointLight, ComponentSpotLight,
};
use crate::render::{Light, ShadowSettings};
use crate::scene::{GameObject, Scene};
use legion::{Entity, IntoQuery};
use nalgebra_glm::Vec3;

/// The ambient light of a scene without ambient lights.
pub(crate) const NO_AMBIENT_LIGHT: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Every enabled directional, point and spot light on an object that `keep`
/// accepts, in no particular order of kind; the light manager groups them.
pub(crate) fn collect_lights(scene: &Scene, keep: &dyn Fn(GameObject) -> bool) -> Vec<Light> {
    let mut lights = collect_point_lights(scene, keep);
    lights.extend(collect_directional_lights(scene, keep));
    lights.extend(collect_spot_lights(scene, keep));
    lights
}

pub(crate) fn collect_point_lights(scene: &Scene, keep: &dyn Fn(GameObject) -> bool) -> Vec<Light> {
    let mut point_lights = Vec::new();
    let mut query = <(Entity, &ComponentPointLight)>::query();
    for (game_object, light) in query
        .iter(scene.world())
        .filter_map(|(entity, light)| scene.game_object_from_entity(*entity).map(|go| (go, light)))
        .filter(|(go, _)| scene.is_component_enabled::<ComponentPointLight>(*go) && keep(*go))
    {
        let color = light.color.to_normalized();
        point_lights.push(Light::Point {
            position: scene.world_transform(game_object).position.into(),
            range: light.radius,
            color: [color[0], color[1], color[2]],
            intensity: light.intensity.max(0.0),
        });
    }
    point_lights
}

pub(crate) fn collect_directional_lights(
    scene: &Scene,
    keep: &dyn Fn(GameObject) -> bool,
) -> Vec<Light> {
    let mut directional_lights = Vec::new();
    let mut query = <(Entity, &ComponentDirectionalLight)>::query();
    for (game_object, light) in query
        .iter(scene.world())
        .filter_map(|(entity, light)| scene.game_object_from_entity(*entity).map(|go| (go, light)))
        .filter(|(go, _)| scene.is_component_enabled::<ComponentDirectionalLight>(*go) && keep(*go))
    {
        let color = light.color.to_normalized();
        directional_lights.push(Light::Directional {
            direction: scene
                .world_transform(game_object)
                .transform_direction(&Vec3::z_axis())
                .into(),
            color: [color[0], color[1], color[2]],
            intensity: light.intensity.max(0.0),
            shadow: light.cast_shadows.then_some(ShadowSettings {
                distance: light.shadow_distance.max(1.0),
                depth_bias: light.depth_bias,
                normal_bias: light.normal_bias,
                source_radius: (light.light_size.max(0.0).to_radians() * 0.5).tan(),
            }),
        })
    }
    directional_lights
}

/// Every enabled spot light, pointing along its object's world +Z like a
/// directional light, with its cone cosines.
pub(crate) fn collect_spot_lights(scene: &Scene, keep: &dyn Fn(GameObject) -> bool) -> Vec<Light> {
    let mut spot_lights = Vec::new();
    let mut query = <(Entity, &ComponentSpotLight)>::query();
    for (game_object, light) in query
        .iter(scene.world())
        .filter_map(|(entity, light)| scene.game_object_from_entity(*entity).map(|go| (go, light)))
        .filter(|(go, _)| scene.is_component_enabled::<ComponentSpotLight>(*go) && keep(*go))
    {
        let transform = scene.world_transform(game_object);
        let direction = transform.transform_direction(&Vec3::z_axis());
        let direction = if direction.norm_squared() > f32::EPSILON {
            direction.normalize()
        } else {
            Vec3::z()
        };
        let (inner, outer) = light.cone_angles();
        let color = light.color.to_normalized();
        spot_lights.push(Light::Spot {
            position: transform.position.into(),
            direction: direction.into(),
            range: light.range.max(0.0),
            cos_inner: inner.to_radians().cos(),
            cos_outer: outer.to_radians().cos(),
            color: [color[0], color[1], color[2]],
            intensity: light.intensity.max(0.0),
            shadow: light.cast_shadows.then_some(ShadowSettings {
                distance: light.shadow_distance.max(0.0),
                depth_bias: light.depth_bias,
                normal_bias: light.normal_bias,
                source_radius: light.light_size.max(0.0) * 0.5,
            }),
        });
    }
    spot_lights
}

/// The sum of the enabled ambient lights' colours times their intensities.
pub(crate) fn collect_ambient_light(scene: &Scene) -> [f32; 4] {
    let mut ambient = NO_AMBIENT_LIGHT;
    let mut query = <(Entity, &ComponentAmbientLight)>::query();
    for (_, light) in query.iter(scene.world()).filter(|(entity, _)| {
        scene
            .game_object_from_entity(**entity)
            .is_some_and(|go| scene.is_component_enabled::<ComponentAmbientLight>(go))
    }) {
        let color = light.color.to_normalized();
        let intensity = light.intensity.max(0.0);
        ambient[0] += color[0] * intensity;
        ambient[1] += color[1] * intensity;
        ambient[2] += color[2] * intensity;
    }
    ambient
}
