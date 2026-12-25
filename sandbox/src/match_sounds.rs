//! The sounds around a match: the menu click, its start and end, and the
//! music.

use calyx_engine::assets::{audio_clip::AudioClip, AssetRef};
use calyx_engine::audio::{Sound, SoundGroup, SoundId};
use calyx_engine::component::{component, ComponentEventContext, ComponentUpdate, HookTarget};
use calyx_engine::input::Input;
use calyx_engine::resource::Resources;
use calyx_engine::runtime::HostCommand;
use calyx_engine::scene::Scene;

use crate::game_state::{ComponentGameState, GamePhase};

/// How long one track takes to fade into the other, in seconds.
const MUSIC_FADE: f32 = 2.0;

/// A match that has gone on for longer, in seconds, is one the player joined.
const JUST_STARTED: f32 = 1.0;

/// Plays the sounds of the menus and the match the scene's Game State is in.
/// A scene without one has none.
#[component(uuid = "a5d1c7e2-3b84-4f69-8c20-7e96f1b0d243", hooks(Update))]
#[derive(Clone, Default)]
#[reflect_attr(name = "Match Sounds")]
#[serde(default)]
pub struct ComponentMatchSounds {
    pub click: AssetRef<AudioClip>,
    pub match_start: AssetRef<AudioClip>,
    pub match_end: AssetRef<AudioClip>,
    /// Loops on the main menu and in the lobby.
    pub menu_music: AssetRef<AudioClip>,
    /// Loops from the start of a match until the player leaves its results.
    pub match_music: AssetRef<AudioClip>,
    /// The phase at the last update.
    #[serde(skip)]
    #[reflect_skip]
    phase: Option<GamePhase>,
    /// The click of Quit, which the game ends after.
    #[serde(skip)]
    #[reflect_skip]
    quit_click: Option<SoundId>,
}

impl ComponentUpdate for ComponentMatchSounds {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext { scene, .. }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let state = scene.query::<ComponentGameState>().next();
        let Some(state) = state.map(|(_, state)| *state) else {
            return;
        };
        let phase = state.current_phase();
        let Some(sounds) = this.write(scene, |sounds| {
            let current = sounds.clone();
            sounds.phase = Some(phase);
            sounds.quit_click = sounds
                .quit_click
                .filter(|click| resources.audio.is_playing(*click));
            current
        }) else {
            return;
        };
        if sounds
            .quit_click
            .is_some_and(|click| !resources.audio.is_playing(click))
        {
            resources.host_commands.push(HostCommand::Quit);
        }
        let music = match phase {
            GamePhase::MainMenu | GamePhase::Lobby => &sounds.menu_music,
            GamePhase::Playing | GamePhase::GameOver => &sounds.match_music,
        };
        resources.audio.play_music(music, MUSIC_FADE);
        // A player who joins a match under way hears neither.
        let sound = match (sounds.phase, phase) {
            (Some(GamePhase::MainMenu | GamePhase::Lobby), GamePhase::Playing)
                if state.phase_elapsed < JUST_STARTED =>
            {
                &sounds.match_start
            }
            (Some(GamePhase::Playing), GamePhase::GameOver) => &sounds.match_end,
            _ => return,
        };
        resources.audio.play(Sound::new(sound));
    }
}

/// Plays the start of a match.
pub(crate) fn play_start(scene: &Scene, resources: &mut Resources) {
    if let Some((_, sounds)) = scene.query::<ComponentMatchSounds>().next() {
        resources.audio.play(Sound::new(&sounds.match_start));
    }
}

/// Plays the click of a menu choice.
pub(crate) fn click(scene: &Scene, resources: &mut Resources) -> Option<SoundId> {
    let (_, sounds) = scene.query::<ComponentMatchSounds>().next()?;
    let click = Sound::new(&sounds.click).group(SoundGroup::Ui);
    Some(resources.audio.play(click))
}

/// Asks the host to leave play once `click` has been heard, or at once
/// without one: leaving play ends every sound.
pub(crate) fn quit_after(scene: &mut Scene, resources: &mut Resources, click: Option<SoundId>) {
    let sounds = scene.objects_with::<ComponentMatchSounds>().next();
    match (sounds, click) {
        (Some(sounds), Some(click)) => {
            let _ = scene.write_component::<ComponentMatchSounds, _>(sounds, |sounds| {
                sounds.quit_click = Some(click);
            });
        }
        _ => resources.host_commands.push(HostCommand::Quit),
    }
}

#[cfg(test)]
mod tests;
