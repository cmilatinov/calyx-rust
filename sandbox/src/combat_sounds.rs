//! The sounds of tanks and combat. The functions that make a shot or a hit
//! visible note it here, and [`ComponentCombatSounds`] plays what was noted,
//! since only an update hook reaches the audio.

use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;

use calyx_engine::assets::{audio_clip::AudioClip, AssetAccess, AssetRef};
use calyx_engine::audio::{AudioManager, Sound, SoundId};
use calyx_engine::component::{
    component, ComponentAudioSource, ComponentEventContext, ComponentID, ComponentUpdate,
    HookTarget,
};
use calyx_engine::input::Input;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, Scene};
use calyx_engine::utils::Uuid;
use nalgebra_glm::Vec3;

use crate::combat::is_tank_combatant;
use crate::hud::ComponentTankHud;
use crate::poise::guns::{ComponentTankGuns, Gun};
use crate::tank::ComponentTankController;

/// Up to how far a sound has its full volume, and from where it is silent, in
/// metres. Nothing in the arena is as far away as a shot can be heard.
const SHOT_DISTANCES: (f32, f32) = (12.0, 200.0);
const HIT_DISTANCES: (f32, f32) = (12.0, 90.0);
const DESTROYED_DISTANCES: (f32, f32) = (15.0, 120.0);
const ENGINE_DISTANCES: (f32, f32) = (4.0, 35.0);

/// Something in combat that is heard where it happens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum CombatSound {
    Shot,
    RailShot,
    /// A tank took a powerup.
    PowerupTaken,
    /// A round hit a tank, a sentry or a practice target.
    TargetHit,
    CoverHit,
    /// Something was destroyed, as the kill with this index in its killer's
    /// streak.
    Destroyed(usize),
}

/// The sound of one rail gun's charge.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ChargeSound {
    id: SoundId,
    /// Seconds into the charge at the last update.
    charged: f32,
    pitch: f32,
}

impl ChargeSound {
    /// The pitch that keeps the sound with its charge, now at `charged`. Slow motion
    /// slows both, and a charge that waits, as behind a block, holds its sound.
    fn pitch_at(&self, charged: f32, time_scale: f32) -> f32 {
        if charged > self.charged {
            time_scale
        } else {
            0.0
        }
    }
}

/// Plays the scene's tank and combat sounds. A scene without one has none, and a clip
/// that is not set is silent.
#[component(uuid = "4f0f3d0b-6f0e-4c57-9b0d-2a86c1d7e3f5", hooks(Update))]
#[derive(Clone)]
#[reflect_attr(name = "Combat Sounds")]
#[serde(default)]
pub struct ComponentCombatSounds {
    pub cannon_fire: AssetRef<AudioClip>,
    /// As long as a reload, and starts with it.
    pub reload: AssetRef<AudioClip>,
    pub target_hit: AssetRef<AudioClip>,
    pub cover_hit: AssetRef<AudioClip>,
    /// One for each kill in a streak. Later kills play the last one.
    pub destroyed: Vec<AssetRef<AudioClip>>,
    pub engine_idle: AssetRef<AudioClip>,
    pub engine_moving: AssetRef<AudioClip>,
    /// As long as the rail gun charges, and starts with it.
    pub rail_charge: AssetRef<AudioClip>,
    pub rail_shot: AssetRef<AudioClip>,
    pub powerup_taken: AssetRef<AudioClip>,
    /// Each volume is a factor of its clip's own amplitude.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub cannon_volume: f32,
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub reload_volume: f32,
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub cover_hit_volume: f32,
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub engine_idle_volume: f32,
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub engine_moving_volume: f32,
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub rail_volume: f32,
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub powerup_volume: f32,
    /// What happened since the last update.
    #[serde(skip)]
    #[reflect_skip]
    noted: Vec<(CombatSound, Vec3)>,
    /// How many kills each tank made since it was last destroyed.
    #[serde(skip)]
    #[reflect_skip]
    streaks: HashMap<Uuid, usize>,
    /// The idle and the moving sound source of each tank.
    #[serde(skip)]
    #[reflect_skip]
    engines: HashMap<Uuid, [Uuid; 2]>,
    /// The sound of the local player's reload while it goes on.
    #[serde(skip)]
    #[reflect_skip]
    reload_sound: Option<SoundId>,
    /// The sound of each tank whose rail gun charges.
    #[serde(skip)]
    #[reflect_skip]
    charge_sounds: HashMap<Uuid, ChargeSound>,
    /// Whether combat was paused at the last update.
    #[serde(skip)]
    #[reflect_skip]
    paused: bool,
}

impl Default for ComponentCombatSounds {
    fn default() -> Self {
        Self {
            cannon_fire: Default::default(),
            reload: Default::default(),
            target_hit: Default::default(),
            cover_hit: Default::default(),
            destroyed: Vec::new(),
            engine_idle: Default::default(),
            engine_moving: Default::default(),
            rail_charge: Default::default(),
            rail_shot: Default::default(),
            powerup_taken: Default::default(),
            cannon_volume: 1.0,
            reload_volume: 1.0,
            cover_hit_volume: 1.0,
            engine_idle_volume: 0.5,
            engine_moving_volume: 0.5,
            rail_volume: 1.0,
            powerup_volume: 1.0,
            noted: Vec::new(),
            streaks: HashMap::new(),
            engines: HashMap::new(),
            reload_sound: None,
            charge_sounds: HashMap::new(),
            paused: false,
        }
    }
}

impl ComponentUpdate for ComponentCombatSounds {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext { scene, .. }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let paused = crate::game_state::combat_paused(scene);
        let Some((mut sounds, noted)) = this.write(scene, |sounds| {
            if sounds.paused && !paused {
                // Another match.
                sounds.streaks.clear();
            }
            sounds.paused = paused;
            let noted = std::mem::take(&mut sounds.noted);
            (sounds.clone(), noted)
        }) else {
            return;
        };
        for (sound, position) in noted {
            sounds.play(&mut resources.audio, sound, position);
        }
        sounds.update_reload(&mut resources.audio, scene);
        sounds.update_charges(&mut resources.audio, scene, resources.time.time_scale);
        let engines = sounds.update_engines(scene, paused);
        let _ = this.write(scene, |component| {
            component.reload_sound = sounds.reload_sound;
            component.charge_sounds = sounds.charge_sounds;
            component.engines = engines;
        });
    }
}

impl ComponentCombatSounds {
    fn play(&self, audio: &mut AudioManager, sound: CombatSound, position: Vec3) {
        let (clip, sound, (loudest, silent)) = match sound {
            CombatSound::Shot => (
                &self.cannon_fire,
                Sound::new(&self.cannon_fire)
                    .volume(self.cannon_volume)
                    .pitch_between(0.96, 1.04),
                SHOT_DISTANCES,
            ),
            CombatSound::RailShot => (
                &self.rail_shot,
                Sound::new(&self.rail_shot).volume(self.rail_volume),
                SHOT_DISTANCES,
            ),
            CombatSound::PowerupTaken => (
                &self.powerup_taken,
                Sound::new(&self.powerup_taken).volume(self.powerup_volume),
                HIT_DISTANCES,
            ),
            CombatSound::TargetHit => (
                &self.target_hit,
                Sound::new(&self.target_hit),
                HIT_DISTANCES,
            ),
            CombatSound::CoverHit => (
                &self.cover_hit,
                Sound::new(&self.cover_hit)
                    .volume(self.cover_hit_volume)
                    .pitch_between(0.92, 1.08),
                HIT_DISTANCES,
            ),
            CombatSound::Destroyed(step) => {
                let Some(clip) = self.destroyed.get(step).or(self.destroyed.last()) else {
                    return;
                };
                (clip, Sound::new(clip), DESTROYED_DISTANCES)
            }
        };
        if is_set(clip) {
            audio.play(sound.at(position, loudest, silent));
        }
    }

    /// Starts the sound of the local player's reload with the reload, and stops
    /// it when the tank is destroyed or the match ends, which hold the reload.
    fn update_reload(&mut self, audio: &mut AudioManager, scene: &Scene) {
        let Some(tank) = scene.objects_with::<ComponentTankHud>().next() else {
            return;
        };
        let progress = scene
            .read_component::<ComponentTankController, _, _>(tank, |controller| {
                controller.reload_progress()
            })
            .flatten();
        if crate::tank::is_halted(scene, tank) {
            if let Some(sound) = self.reload_sound.take() {
                audio.stop(sound);
            }
        } else if let Some(progress) = progress {
            // One that goes on after a respawn plays faster, to end with the
            // reload. With less than half left it would no longer be a bolt.
            if self.reload_sound.is_none() && progress <= 0.5 && is_set(&self.reload) {
                let pitch = (1.0 - progress).recip();
                // Heard from inside the tank, which moves on while it plays.
                let sound = Sound::new(&self.reload)
                    .volume(self.reload_volume)
                    .pitch(pitch);
                self.reload_sound = Some(audio.play(sound));
            }
        } else {
            self.reload_sound = None;
        }
    }

    /// Starts the sound of a rail gun with its charge, and stops it when the charge
    /// ends, also when the gun was put away or the tank knocked down.
    fn update_charges(&mut self, audio: &mut AudioManager, scene: &Scene, time_scale: f32) {
        if !is_set(&self.rail_charge) {
            return;
        }
        let mut before = std::mem::take(&mut self.charge_sounds);
        for tank in scene.objects_with::<ComponentTankGuns>() {
            let charged = scene
                .read_component::<ComponentTankGuns, _, _>(tank, |guns| {
                    let rail = guns.state.current == Gun::RailGun;
                    guns.state.charging.filter(|_| rail)
                })
                .flatten();
            let Some(charged) = charged else {
                continue;
            };
            let id = scene.uuid(tank);
            let sound = if let Some(mut sound) = before.remove(&id) {
                let pitch = sound.pitch_at(charged, time_scale);
                if pitch != sound.pitch {
                    audio.set_pitch(sound.id, pitch);
                }
                sound.charged = charged;
                sound.pitch = pitch;
                sound
            } else {
                let (loudest, silent) = SHOT_DISTANCES;
                let position = scene.world_transform(tank).position;
                let sound = Sound::new(&self.rail_charge)
                    .volume(self.rail_volume)
                    .pitch(time_scale)
                    .at(position, loudest, silent);
                ChargeSound {
                    id: audio.play(sound),
                    charged,
                    pitch: time_scale,
                }
            };
            self.charge_sounds.insert(id, sound);
        }
        for sound in before.into_values() {
            audio.stop(sound.id);
        }
    }

    /// Sets how loud every tank's engine is now, and returns the sources of
    /// the tanks there are.
    fn update_engines(&self, scene: &mut Scene, paused: bool) -> HashMap<Uuid, [Uuid; 2]> {
        let mut engines = HashMap::new();
        if !is_set(&self.engine_idle) && !is_set(&self.engine_moving) {
            return engines;
        }
        let tanks: Vec<_> = crate::vision::tank_combatants(scene).collect();
        for tank in tanks {
            let id = scene.uuid(tank);
            let sources = self.engines.get(&id).copied().unwrap_or_else(|| {
                [
                    engine_source(scene, tank, "Engine Idle", &self.engine_idle),
                    engine_source(scene, tank, "Engine Moving", &self.engine_moving),
                ]
            });
            engines.insert(id, sources);
            let presence = if paused {
                0.0
            } else {
                engine_presence(scene, tank)
            };
            let [idle, moving] = engine_mix(scene, tank);
            let volumes = [
                presence * idle * self.engine_idle_volume,
                presence * moving * self.engine_moving_volume,
            ];
            for (source, volume) in sources.into_iter().zip(volumes) {
                if let Some(source) = scene.find(source) {
                    let _ = scene.write_component::<ComponentAudioSource, _>(source, |source| {
                        source.volume = volume;
                    });
                }
            }
        }
        engines
    }
}

fn is_set(clip: &AssetRef<AudioClip>) -> bool {
    !clip.id().is_nil()
}

/// Adds a silent loop of `clip` to `tank`.
fn engine_source(
    scene: &mut Scene,
    tank: GameObject,
    name: &str,
    clip: &AssetRef<AudioClip>,
) -> Uuid {
    let source = scene.create(
        Some(ComponentID {
            name: name.into(),
            ..Default::default()
        }),
        Some(tank),
    );
    let (loudest_distance, silent_distance) = ENGINE_DISTANCES;
    scene.add_component(
        source,
        ComponentAudioSource {
            clip: clip.clone(),
            volume: 0.0,
            looped: true,
            loudest_distance,
            silent_distance,
            ..Default::default()
        },
    );
    scene.uuid(source)
}

/// How much of `tank`'s engine the local player may hear: nothing of a
/// destroyed tank or one that fog or brush hides, and as much of one that
/// fades as is visible.
fn engine_presence(scene: &Scene, tank: GameObject) -> f32 {
    if !crate::vision::is_live_tank(scene, tank) {
        return 0.0;
    }
    let id = scene.uuid(tank);
    crate::vision::local_player(scene)
        .and_then(|player| crate::vision::read_fog(scene, player, |fog| fog.state.presence(id)))
        .flatten()
        .unwrap_or(1.0)
}

/// The volumes of `tank`'s idle and moving loops at its speed. The two
/// together are about as loud at every speed.
fn engine_mix(scene: &Scene, tank: GameObject) -> [f32; 2] {
    let share = scene
        .read_component::<ComponentTankController, _, _>(tank, |controller| {
            controller.speed.abs() / controller.move_speed.max(f32::EPSILON)
        })
        .unwrap_or(0.0)
        .clamp(0.0, 1.0);
    let (moving, idle) = (share * FRAC_PI_2).sin_cos();
    [idle, moving]
}

/// Has the scene's [`ComponentCombatSounds`] play `sound` at `position`.
pub(crate) fn note(scene: &mut Scene, sound: CombatSound, position: Vec3) {
    with_sounds(scene, |sounds| sounds.noted.push((sound, position)));
}

/// Notes that `victim` was destroyed at `position`, one step further in its
/// killer's streak. The victim's own streak ends.
pub(crate) fn note_kill(
    scene: &mut Scene,
    killer: Option<GameObject>,
    victim: Option<GameObject>,
    position: Vec3,
) {
    // A sentry has no streak, and neither do kills of one's own side.
    let killer = killer
        .filter(|&killer| {
            let friendly =
                victim.is_some_and(|victim| crate::vision::is_friendly(scene, killer, victim));
            is_tank_combatant(scene, killer) && !friendly
        })
        .map(|killer| scene.uuid(killer));
    let victim = victim.map(|victim| scene.uuid(victim));
    with_sounds(scene, |sounds| {
        let step = killer.map_or(0, |killer| {
            let kills = sounds.streaks.entry(killer).or_default();
            *kills += 1;
            *kills - 1
        });
        if let Some(victim) = victim {
            sounds.streaks.remove(&victim);
        }
        sounds.noted.push((CombatSound::Destroyed(step), position));
    });
}

/// Ends every tank's streak and the sound of a reload, for another match.
pub(crate) fn start_over(scene: &mut Scene, audio: &mut AudioManager) {
    with_sounds(scene, |sounds| {
        sounds.streaks.clear();
        if let Some(sound) = sounds.reload_sound.take() {
            audio.stop(sound);
        }
        for (_, sound) in sounds.charge_sounds.drain() {
            audio.stop(sound.id);
        }
    });
}

fn with_sounds(scene: &mut Scene, change: impl FnOnce(&mut ComponentCombatSounds)) {
    let sounds = scene.objects_with::<ComponentCombatSounds>().next();
    if let Some(sounds) = sounds {
        let _ = scene.write_component::<ComponentCombatSounds, _>(sounds, change);
    }
}

#[cfg(test)]
pub(crate) mod tests;
