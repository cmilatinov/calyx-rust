//! Short-lived firing effects and the sounds that go with them. Emitters live outside the projectile's
//! hierarchy so smoke already emitted can drain after a hit or expiry.
use calyx_engine::assets::{texture::Texture, AssetRef};
use calyx_engine::component::{
    component, ComponentEventContext, ComponentID, ComponentMesh, ComponentParticleSystem,
    ComponentPointLight, ComponentUpdate, HookTarget, ParticleBillboard, ParticleBlendMode,
    ParticleColorOverLifetime, ParticleEmission, ParticleForces, ParticleSizeOverLifetime,
    ParticleSpawnShape, ParticleVelocity,
};
use calyx_engine::input::Input;
use calyx_engine::math::{Color, Curve, CurveKey, Gradient, GradientKey, ScalarValue, Transform};
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, GameObjectRef, Scene};
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec3, Vec3};

use crate::combat_sounds::{self, CombatSound};

const SMOKE_LIFETIME: f32 = 0.45;

/// `game/materials/ember`, the glowing amber of rounds.
const SIGNAL_MATERIAL: &str = "38769fe0-eb3a-543a-bfc5-9ad1ce971c3d";
/// How bright the particles of flashes and sparks glow.
const SIGNAL_INTENSITY: f32 = 30.0;
/// How bright the sparks of powerups glow: enough to stand out, and not so
/// much that their colours turn white.
const GLOW_INTENSITY: f32 = 1.5;

/// The amber of flashes and sparks, which fades out.
fn signal_color() -> ParticleColorOverLifetime {
    const RGB: [f32; 3] = [1.0, 0.43415, 0.0];
    ParticleColorOverLifetime {
        gradient: Gradient::linear([RGB[0], RGB[1], RGB[2], 1.0], [RGB[0], RGB[1], RGB[2], 0.0]),
    }
}

/// Deletes a transient emitter after emission and its final particles end.
#[component(uuid = "f6245bf4-8c20-4cb9-a352-1b1389029a9c", hooks(Update))]
#[derive(Clone, Copy, Default)]
#[reflect_attr(name = "Combat Effect Lifetime")]
#[serde(default)]
pub struct ComponentCombatEffectLifetime {
    pub remaining: f32,
    pub follow: GameObjectRef,
    /// The tank it gives away: brush that hides the tank hides it too.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) gives_away: Option<GameObjectRef>,
}

impl ComponentUpdate for ComponentCombatEffectLifetime {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext { scene, .. }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        update_effect(scene, this.game_object(), resources.time.delta_time());
    }
}

fn update_effect(scene: &mut Scene, object: GameObject, dt: f32) {
    let Some(mut effect) =
        scene.read_component::<ComponentCombatEffectLifetime, _, _>(object, |e| *e)
    else {
        return;
    };
    if !effect.follow.id().is_nil() {
        if let Some(source) = effect.follow.game_object(scene) {
            let position = scene.world_transform(source).position;
            scene.set_world_transform(
                object,
                Transform::from_xyz(position.x, position.y, position.z).matrix(),
            );
        } else {
            // Keep world-space particles alive, with no more emission.
            scene.write_component::<ComponentParticleSystem, _>(object, |system| {
                system.active = false
            });
            effect.follow = Default::default();
            effect.remaining = effect.remaining.min(SMOKE_LIFETIME);
        }
    }
    effect.remaining -= dt.max(0.0);
    if effect.remaining <= 0.0 {
        scene.delete(object);
    } else {
        scene.write_component::<ComponentCombatEffectLifetime, _>(object, |e| *e = effect);
    }
}

pub(crate) fn shell_visual() -> ComponentMesh {
    ComponentMesh {
        mesh: AssetRef::from_id(
            "52c056b4-6dfb-1859-6023-23693f3ff263"
                .parse()
                .expect("shell mesh id"),
        ),
        material: AssetRef::from_id(SIGNAL_MATERIAL.parse().expect("shell material id")),
        cast_shadows: false,
        shadow_only: false,
    }
}

pub(crate) fn spawn_round_visual(scene: &mut Scene, projectile: GameObject) {
    // Keep the physics transform and radius untouched. Visual dimensions are
    // in metres, independently of the firing tank's collision radius.
    let parent_scale = scene.world_transform(projectile).scale.x.max(f32::EPSILON);
    for (name, position, scale) in [
        ("Round", Vec3::zeros(), vec3(0.2, 0.2, 0.2)),
        ("Luminous Tail", vec3(0.0, 0.0, -0.8), vec3(0.09, 0.09, 0.8)),
    ] {
        let part = scene.create(
            Some(ComponentID {
                name: name.into(),
                ..Default::default()
            }),
            Some(projectile),
        );
        scene.set_transform(
            part,
            &Transform::from_components(
                position / parent_scale,
                UnitQuaternion::identity(),
                scale / parent_scale,
            )
            .matrix(),
        );
        scene.add_component(part, shell_visual());
    }
    scene.add_component(projectile, signal_light(1.5, 3.0));
}

/// The sparks and the light round a tank with a powerup that glows in
/// `color`.
pub(crate) fn aura(color: Color) -> (ComponentParticleSystem, ComponentPointLight) {
    let mut sparks = burst(0, 0.8);
    sparks.emission = ParticleEmission {
        looping: true,
        rate: ScalarValue::Constant(45.0),
        burst_count: 0,
        max_particles: 48,
        duration: 1.0,
    };
    sparks.shape = ParticleSpawnShape::Sphere { radius: 1.5 };
    sparks.velocity = ParticleVelocity {
        initial: vec3(0.0, 2.2, 0.0),
        randomness: vec3(0.5, 0.8, 0.5),
    };
    sparks.size = ParticleSizeOverLifetime::linear(0.42, 0.08, 0.1);
    sparks.color = fading(color);
    sparks.rendering.texture = Default::default();
    sparks.rendering.blend_mode = ParticleBlendMode::Alpha;
    sparks.rendering.intensity = GLOW_INTENSITY;
    let light = ComponentPointLight {
        color,
        intensity: 6.0,
        radius: 4.5,
    };
    (sparks, light)
}

/// Sparks in `color` where a tank took a powerup at `position`, with its
/// sound. Returns the emitter.
pub(crate) fn spawn_powerup_burst(scene: &mut Scene, position: Vec3, color: Color) -> GameObject {
    const LIFETIME: f32 = 0.6;
    combat_sounds::note(scene, CombatSound::PowerupTaken, position);
    let mut sparks = burst(28, LIFETIME);
    sparks.velocity = ParticleVelocity {
        initial: vec3(0.0, 2.5, 0.0),
        randomness: vec3(4.5, 1.5, 4.5),
    };
    sparks.size = ParticleSizeOverLifetime::linear(0.5, 0.0, 0.1);
    sparks.color = fading(color);
    sparks.rendering.texture = Default::default();
    sparks.rendering.blend_mode = ParticleBlendMode::Alpha;
    sparks.rendering.intensity = GLOW_INTENSITY;
    let sparks = emitter(
        scene,
        "Powerup Sparks",
        position,
        sparks,
        LIFETIME + 0.05,
        Default::default(),
    );
    crate::vision::refresh(scene, &[sparks]);
    sparks
}

/// `color`, fading out over a particle's life.
fn fading(color: Color) -> ParticleColorOverLifetime {
    let [red, green, blue, _] = color.to_array();
    ParticleColorOverLifetime::linear(color, Color::from_rgba_unmultiplied(red, green, blue, 0))
}

fn signal_light(intensity: f32, radius: f32) -> ComponentPointLight {
    ComponentPointLight {
        color: Color::from_rgb(255, 176, 0),
        intensity,
        radius,
    }
}

fn puff_texture() -> AssetRef<Texture> {
    AssetRef::from_id(
        "7a2bd53d-83b7-4821-a54e-1fa6586225d4"
            .parse()
            .expect("shared puff texture id"),
    )
}

fn emitter(
    scene: &mut Scene,
    name: &str,
    position: Vec3,
    system: ComponentParticleSystem,
    lifetime: f32,
    follow: GameObjectRef,
) -> GameObject {
    let object = scene.create(
        Some(ComponentID {
            name: name.into(),
            ..Default::default()
        }),
        None,
    );
    scene.set_world_transform(
        object,
        Transform::from_xyz(position.x, position.y, position.z).matrix(),
    );
    scene.add_component(object, system);
    scene.add_component(
        object,
        ComponentCombatEffectLifetime {
            remaining: lifetime,
            follow,
            gives_away: None,
        },
    );
    object
}

fn burst(count: u32, lifetime: f32) -> ComponentParticleSystem {
    let mut system = ComponentParticleSystem::default();
    system.emission = ParticleEmission {
        looping: false,
        rate: ScalarValue::Constant(0.0),
        burst_count: count,
        max_particles: count,
        duration: 0.01,
    };
    system.shape = ParticleSpawnShape::Sphere { radius: 0.08 };
    system.lifetime = ScalarValue::RandomBetween {
        min: lifetime * 0.65,
        max: lifetime,
    };
    system.forces = ParticleForces {
        acceleration: Vec3::zeros(),
    };
    system.rendering.texture = puff_texture();
    system
}

pub(crate) fn spawn_shot(
    scene: &mut Scene,
    projectile: GameObject,
    position: Vec3,
    rotation: UnitQuaternion<f32>,
    flight_time: f32,
) -> [GameObject; 2] {
    combat_sounds::note(scene, CombatSound::Shot, position);
    let mut flash = burst(1, 0.1);
    flash.shape = ParticleSpawnShape::Sphere { radius: 0.0 };
    flash.lifetime = ScalarValue::RandomBetween { min: 0.1, max: 0.1 };
    flash.velocity = ParticleVelocity {
        initial: Vec3::zeros(),
        randomness: Vec3::zeros(),
    };
    flash.size = ParticleSizeOverLifetime::linear(0.64, 0.32, 0.0);
    flash.color = signal_color();
    flash.rendering.texture = Default::default();
    flash.rendering.intensity = SIGNAL_INTENSITY;
    flash.rendering.min_screen_size = 0.0;
    flash.rendering.billboard = ParticleBillboard::Directional {
        direction: rotation * vec3(0.0, 0.0, 1.0),
        length_scale: 1.5625,
    };
    let muzzle = emitter(
        scene,
        "Muzzle Flash",
        position + rotation * vec3(0.0, 0.0, 0.25),
        flash,
        0.1,
        Default::default(),
    );
    scene.add_component(muzzle, signal_light(3.0, 4.0));

    let mut smoke = burst(1, SMOKE_LIFETIME);
    smoke.emission = ParticleEmission {
        looping: false,
        rate: ScalarValue::Constant(40.0),
        burst_count: 1,
        max_particles: 24,
        duration: flight_time.max(0.0),
    };
    smoke.shape = ParticleSpawnShape::Sphere { radius: 0.045 };
    smoke.velocity = ParticleVelocity {
        initial: vec3(0.0, 0.15, 0.0),
        randomness: vec3(0.12, 0.12, 0.12),
    };
    smoke.size = ParticleSizeOverLifetime::linear(0.10, 0.32, 0.025);
    smoke.color = ParticleColorOverLifetime::linear(
        Color::from_rgba_unmultiplied(170, 164, 148, 65),
        Color::from_rgba_unmultiplied(170, 164, 148, 0),
    );
    smoke.rendering.blend_mode = ParticleBlendMode::Alpha;
    smoke.rendering.min_screen_size = 0.0;
    let source = GameObjectRef::new(scene.uuid(projectile));
    let smoke = emitter(
        scene,
        "Shell Smoke Trail",
        position,
        smoke,
        flight_time + SMOKE_LIFETIME,
        source,
    );
    [muzzle, smoke]
}

/// Spawns a hit effect at `position` and returns its emitter.
pub(crate) fn spawn_impact(scene: &mut Scene, position: Vec3, tank: bool) -> GameObject {
    let sound = if tank {
        CombatSound::TargetHit
    } else {
        CombatSound::CoverHit
    };
    combat_sounds::note(scene, sound, position);
    let lifetime = if tank { 0.5 } else { 0.55 };
    let mut system = burst(if tank { 24 } else { 10 }, lifetime);
    system.velocity = ParticleVelocity {
        initial: vec3(0.0, 1.2, 0.0),
        randomness: if tank {
            vec3(3.0, 2.0, 3.0)
        } else {
            vec3(1.4, 0.9, 1.4)
        },
    };
    system.forces.acceleration = if tank {
        vec3(0.0, -5.0, 0.0)
    } else {
        vec3(0.0, 0.4, 0.0)
    };
    system.size = if tank {
        ParticleSizeOverLifetime::linear(0.25, 0.0, 0.06)
    } else {
        ParticleSizeOverLifetime::linear(0.3, 0.95, 0.1)
    };
    system.color = if tank {
        ParticleColorOverLifetime::linear(Color::from_rgb(255, 185, 55), Color::TRANSPARENT)
    } else {
        ParticleColorOverLifetime::linear(
            Color::from_rgba_unmultiplied(191, 179, 153, 190),
            Color::from_rgba_unmultiplied(191, 179, 153, 0),
        )
    };
    system.rendering.blend_mode = if tank {
        ParticleBlendMode::Additive
    } else {
        ParticleBlendMode::Alpha
    };
    system.rendering.min_screen_size = 0.0;
    if tank {
        system.rendering.texture = Default::default();
        system.rendering.intensity = SIGNAL_INTENSITY;
        system.rendering.min_screen_size = 1.5;
        system.rendering.billboard = ParticleBillboard::VelocityAligned { length_scale: 5.5 };
        // Hold a readable streak through the initial outward burst, then fade.
        system.size = ParticleSizeOverLifetime {
            size: ScalarValue::Curve(Curve::new(vec![
                CurveKey::new(0.0, 0.18),
                CurveKey::new(0.3, 0.18),
                CurveKey::new(1.0, 0.0),
            ])),
            randomness: 0.035,
        };
        system.color = signal_color();
        let color = system.color.gradient.keys[0].color;
        system.color.gradient.insert(GradientKey::new(0.35, color));
    }
    let impact = emitter(
        scene,
        if tank {
            "Tank Impact Sparks"
        } else {
            "Cover Impact Dust"
        },
        position,
        system,
        lifetime + 0.05,
        Default::default(),
    );
    // One out of the player's sight never flashes into view.
    crate::vision::refresh(scene, &[impact]);
    impact
}

/// Throws up dust in `color` from the box between `least` and `most`, where
/// something broke. Returns its emitter.
pub(crate) fn spawn_dust(scene: &mut Scene, least: Vec3, most: Vec3, color: Color) -> GameObject {
    const LIFETIME: f32 = 0.9;
    let size = most - least;
    let across = size.x.max(size.z);
    let mut system = burst((10.0 + across * 4.0).min(36.0) as u32, LIFETIME);
    system.shape = ParticleSpawnShape::Sphere {
        radius: across * 0.4,
    };
    system.velocity = ParticleVelocity {
        initial: vec3(0.0, 1.0, 0.0),
        randomness: vec3(2.0, 0.8, 2.0),
    };
    system.size = ParticleSizeOverLifetime::linear(0.5, 1.7, 0.25);
    let [red, green, blue, _] = color.to_array();
    system.color = ParticleColorOverLifetime::linear(
        Color::from_rgba_unmultiplied(red, green, blue, 170),
        Color::from_rgba_unmultiplied(red, green, blue, 0),
    );
    system.rendering.blend_mode = ParticleBlendMode::Alpha;
    system.rendering.min_screen_size = 0.0;
    let at = (least + most) * 0.5;
    let dust = emitter(
        scene,
        "Breaking Dust",
        vec3(at.x, least.y + size.y.min(1.6) * 0.5, at.z),
        system,
        LIFETIME + 0.05,
        Default::default(),
    );
    crate::vision::refresh(scene, &[dust]);
    dust
}

#[cfg(test)]
mod tests;
