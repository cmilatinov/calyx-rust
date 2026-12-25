use std::collections::HashMap;

use super::hearing::Place;
use super::manager::{AudioManager, Sound, SoundId};
use crate::assets::AssetAccess;
use crate::component::ComponentAudioSource;
use crate::scene::{GameObject, Scene};

/// The sounds of a scene's [`ComponentAudioSource`]s.
#[derive(Default)]
pub(super) struct Sources {
    /// The last sound of each enabled source, if it played one.
    sounds: HashMap<GameObject, Option<SoundId>>,
}

/// What a source's sound plays like in this frame.
pub(super) struct SourceSound {
    pub id: SoundId,
    pub volume: f32,
    pub pitch: f32,
    pub place: Place,
}

impl Sources {
    /// Asks `audio` to play the sources that start and to stop the ones that
    /// are gone, and returns how the sounds of the others play now.
    pub fn update(&mut self, audio: &mut AudioManager, scene: &Scene) -> Vec<SourceSound> {
        // In world order, so a headless game starts them the same way every time.
        let present: Vec<_> = scene
            .query::<ComponentAudioSource>()
            .filter(|(object, source)| {
                !source.clip.id().is_nil()
                    && scene.is_component_enabled::<ComponentAudioSource>(*object)
            })
            .collect();
        let sources: HashMap<_, _> = present.iter().copied().collect();
        self.sounds.retain(|object, sound| {
            let stays = sources.contains_key(object);
            if let (false, Some(sound)) = (stays, sound) {
                audio.stop(*sound);
            }
            stays
        });
        for (object, source) in &present {
            self.sounds
                .entry(*object)
                .or_insert_with(|| source.play_on_start.then(|| audio.play(sound_of(source))));
        }
        for (object, plays) in std::mem::take(&mut audio.source_requests) {
            let (Some(source), Some(sound)) = (sources.get(&object), self.sounds.get_mut(&object))
            else {
                continue;
            };
            if let Some(previous) = sound.take() {
                audio.stop(previous);
            }
            if plays {
                *sound = Some(audio.play(sound_of(source)));
            }
        }
        self.sounds
            .iter()
            .filter_map(|(object, sound)| {
                let source = sources.get(object)?;
                Some(SourceSound {
                    id: (*sound)?,
                    volume: source.volume,
                    pitch: source.pitch,
                    place: Place {
                        position: scene.world_transform(*object).position,
                        loudest_distance: source.loudest_distance,
                        silent_distance: source.silent_distance,
                    },
                })
            })
            .collect()
    }
}

fn sound_of(source: &ComponentAudioSource) -> Sound {
    let sound = Sound::new(&source.clip)
        .group(source.group)
        .max_copies(usize::MAX);
    if source.looped {
        sound.looped()
    } else {
        sound
    }
}
