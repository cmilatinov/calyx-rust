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
use crate::map_palette::MapPalette;

const SMOKE_LIFETIME: f32 = 0.45;

/// The map's combat signals use the same palette as its look-dev rig.
#[component(uuid = "0c190930-9a40-49c8-84a0-c35a48c57c0e")]
#[derive(Clone, Copy, Default)]
#[reflect_attr(name = "Combat Palette")]
#[serde(default)]
pub struct ComponentCombatPalette {
    pub palette: MapPalette,
}

impl ComponentCombatPalette {
    pub(crate) fn in_scene(scene: &Scene) -> Self {
        scene
            .objects_with::<Self>()
            .find_map(|object| scene.read_component::<Self, _, _>(object, |palette| *palette))
            .unwrap_or_default()
    }

    fn material(self) -> &'static str {
        match self.palette {
            MapPalette::Sunny => "38769fe0-eb3a-543a-bfc5-9ad1ce971c3d",
            MapPalette::Sunbaked => "b8f3abdd-57c2-56a0-8178-3aae785d9351",
            MapPalette::Moonlit => "8b8c4290-d872-482d-a9c1-a4e3167496e8",
        }
    }

    fn intensity(self) -> f32 {
        match self.palette {
            MapPalette::Sunny => 30.0,
            MapPalette::Sunbaked => 40.0,
            MapPalette::Moonlit => 2.0,
        }
    }

    fn color(self) -> ParticleColorOverLifetime {
        let rgb = match self.palette {
            MapPalette::Sunny => [1.0, 0.43415, 0.0],
            MapPalette::Sunbaked => [1.0, 0.46208, 0.06301],
            MapPalette::Moonlit => [1.0, 0.38133, 0.05127],
        };
        ParticleColorOverLifetime {
            gradient: Gradient::linear(
                [rgb[0], rgb[1], rgb[2], 1.0],
                [rgb[0], rgb[1], rgb[2], 0.0],
            ),
        }
    }

    fn shell_light(self) -> ComponentPointLight {
        if self.palette == MapPalette::Moonlit {
            signal_light(self, 0.3, 2.0)
        } else {
            signal_light(self, 1.5, 3.0)
        }
    }

    fn muzzle_light(self) -> ComponentPointLight {
        if self.palette == MapPalette::Moonlit {
            signal_light(self, 1.0, 2.5)
        } else {
            signal_light(self, 3.0, 4.0)
        }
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

pub(crate) fn shell_visual(palette: ComponentCombatPalette) -> ComponentMesh {
    // The same sphere and emissive material as the approved look-dev rounds.
    ComponentMesh {
        mesh: AssetRef::from_id(
            "52c056b4-6dfb-1859-6023-23693f3ff263"
                .parse()
                .expect("shell mesh id"),
        ),
        material: AssetRef::from_id(palette.material().parse().expect("shell material id")),
        cast_shadows: false,
    }
}

pub(crate) fn spawn_round_visual(scene: &mut Scene, projectile: GameObject) {
    // Keep the physics transform and radius untouched. Visual dimensions are
    // in metres, exactly as authored in tank_direction.cxscene, independently
    // of the firing tank's collision radius.
    let parent_scale = scene.world_transform(projectile).scale.x.max(f32::EPSILON);
    let palette = ComponentCombatPalette::in_scene(scene);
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
        scene.add_component(part, shell_visual(palette));
    }
    scene.add_component(projectile, palette.shell_light());
}

fn signal_light(
    palette: ComponentCombatPalette,
    intensity: f32,
    radius: f32,
) -> ComponentPointLight {
    ComponentPointLight {
        color: match palette.palette {
            MapPalette::Sunny => Color::from_rgb(255, 176, 0),
            MapPalette::Sunbaked => Color::from_rgb(255, 181, 71),
            MapPalette::Moonlit => Color::from_rgb(255, 166, 64),
        },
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
    let palette = ComponentCombatPalette::in_scene(scene);
    let mut flash = burst(1, 0.1);
    flash.shape = ParticleSpawnShape::Sphere { radius: 0.0 };
    flash.lifetime = ScalarValue::RandomBetween { min: 0.1, max: 0.1 };
    flash.velocity = ParticleVelocity {
        initial: Vec3::zeros(),
        randomness: Vec3::zeros(),
    };
    flash.size = ParticleSizeOverLifetime::linear(0.64, 0.32, 0.0);
    flash.color = palette.color();
    flash.rendering.texture = Default::default();
    flash.rendering.intensity = palette.intensity();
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
    scene.add_component(muzzle, palette.muzzle_light());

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
        let palette = ComponentCombatPalette::in_scene(scene);
        system.rendering.texture = Default::default();
        system.rendering.intensity = if palette.palette == MapPalette::Moonlit {
            4.0
        } else {
            30.0
        };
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
        system.color = palette.color();
        let color = system.color.gradient.keys[0].color;
        system.color.gradient.insert(GradientKey::new(0.35, color));
    }
    emitter(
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
    )
}

#[cfg(test)]
mod tests;
