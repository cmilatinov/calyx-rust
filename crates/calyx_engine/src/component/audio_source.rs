use nalgebra_glm::vec4;

use crate as calyx_engine;
use crate::assets::audio_clip::AudioClip;
use crate::assets::AssetRef;
use crate::audio::SoundGroup;
use crate::component::{component, ComponentGizmos, ComponentReadContext, HookTarget};
use crate::render::Gizmos;

/// Plays a clip from where its object is, in play. It gets quieter with
/// distance and is heard from its direction.
///
/// The sound stops when the object is deleted or the component is removed or
/// disabled, and enabled again the component starts over. Volume, pitch and
/// distances change while it plays. The other fields apply from the next play.
// The audio output stops the sound of a disabled source.
#[component(
    uuid = "7c0b5c0e-2b39-4d0e-8a55-3d1c7e6a94f2",
    hooks(Gizmos),
    can_disable
)]
#[reflect_attr(name = "Audio Source")]
#[serde(default)]
pub struct ComponentAudioSource {
    pub clip: AssetRef<AudioClip>,
    /// A factor of the clip's own amplitude.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub volume: f32,
    /// A factor of the clip's speed: 2 is twice as fast and an octave higher.
    #[reflect_attr(min = 0.01, speed = 0.01)]
    pub pitch: f32,
    pub looped: bool,
    /// Plays as soon as the object is in the scene that plays. Otherwise
    /// [`AudioManager::play_source`](crate::audio::AudioManager::play_source)
    /// starts it.
    pub play_on_start: bool,
    pub group: SoundGroup,
    /// Up to this distance from the listener it has its full volume.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub loudest_distance: f32,
    /// From this distance on it is silent.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub silent_distance: f32,
}

impl Default for ComponentAudioSource {
    fn default() -> Self {
        Self {
            clip: Default::default(),
            volume: 1.0,
            pitch: 1.0,
            looped: false,
            play_on_start: true,
            group: SoundGroup::Effects,
            loudest_distance: 5.0,
            silent_distance: 50.0,
        }
    }
}

impl ComponentGizmos for ComponentAudioSource {
    fn draw_gizmos(this: HookTarget<Self>, ctx: ComponentReadContext, gizmos: &mut Gizmos) {
        let ComponentReadContext {
            scene, game_object, ..
        } = ctx;
        if gizmos.selected_object() != Some(scene.uuid(game_object)) {
            return;
        }
        this.read(scene, |source| {
            let position = scene.world_transform(game_object).position;
            gizmos.set_color(&vec4(1.0, 0.75, 0.2, 1.0));
            gizmos.wire_sphere(&position, source.loudest_distance);
            gizmos.set_color(&vec4(1.0, 0.75, 0.2, 0.4));
            gizmos.wire_sphere(&position, source.silent_distance);
        });
    }
}

#[cfg(test)]
mod tests;
