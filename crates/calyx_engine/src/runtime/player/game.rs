//! One frame of the player's game: remote commands, the scene update and the
//! HUD. It draws into whatever egui pass it is given, so it needs no window.

use super::remote::PlayerRemote;
use super::scene_assets::SceneAssets;
use crate::audio::AudioHold;
use crate::context::{GameContext, UpdatedScene};
use crate::input::{GamepadReader, Input};
use crate::profiler;
use crate::runtime::{HostCommand, HEADLESS_STEP};
use crate::scene::SceneHud;
use crate::ui::{UiHost, UiInput};
use egui::load::SizedTexture;
use egui::{Context, Direction, Image, ImageSource, InnerResponse, Layout, Rect, Response, Sense};
use std::time::{Duration, Instant};

/// How long a headless player sleeps between looks at a scene's loading
/// assets.
const LOAD_SLEEP: Duration = Duration::from_millis(1);

/// Whether the game runs, as remote commands and the game itself leave it.
pub(super) struct RunState {
    /// Time, the network, the scene and its input hold still, while the
    /// frames go on.
    pub paused: bool,
    /// The player should end.
    pub quit: bool,
}

/// The game a player runs, with what its frames carry over to the next.
pub(super) struct PlayerGame {
    game: GameContext,
    assets: SceneAssets,
    hud: SceneHud,
    /// `None` in a headless player, where a pad someone holds must not
    /// change what a script does.
    gamepads: Option<GamepadReader>,
    state: RunState,
    remote: Option<PlayerRemote>,
}

impl PlayerGame {
    /// Runs the current scene of `game`, controlled through `remote` when it
    /// is given.
    pub fn new(mut game: GameContext, remote: Option<PlayerRemote>) -> Self {
        let headless = remote.as_ref().is_some_and(PlayerRemote::is_headless);
        game.resources.waits_for_background_work = headless;
        Self {
            game,
            assets: SceneAssets::default(),
            hud: SceneHud::default(),
            gamepads: (!headless).then(GamepadReader::new),
            state: RunState {
                paused: headless,
                quit: false,
            },
            remote,
        }
    }

    pub fn context(&self) -> &GameContext {
        &self.game
    }

    #[cfg(test)]
    pub fn context_mut(&mut self) -> &mut GameContext {
        &mut self.game
    }

    /// Adds the input a remote client scheduled for this frame. Runs before
    /// the frame's egui pass begins.
    pub fn inject_input(&mut self, raw_input: &mut egui::RawInput) {
        if !self.scene_is_loaded() {
            return;
        }
        if let Some(remote) = &mut self.remote {
            raw_input.events.extend(remote.take_scheduled_events());
        }
    }

    pub fn is_paused(&self) -> bool {
        self.state.paused
    }

    /// Whether the game or a remote client asked the player to end.
    pub fn quit_requested(&self) -> bool {
        self.state.quit
    }

    /// Runs the commands remote clients sent since the last call. The host
    /// calls it before [`Self::update`], so a `play`, `pause` or
    /// `step_frames` applies to that frame. Commands wait while a scene's
    /// assets load, so each finds the scene running.
    pub fn run_commands(&mut self, ctx: &Context) {
        if !self.scene_is_loaded() {
            return;
        }
        if let Some(remote) = &mut self.remote {
            let started = Instant::now();
            remote.run_commands(ctx, &self.game, &mut self.state);
            // A capture can take long, and no game time passes meanwhile.
            self.game.resources.time.exclude(started.elapsed());
        }
    }

    /// Answers the captures that are done, for a host that runs no frame.
    pub fn finish_captures(&mut self) {
        if let Some(remote) = &mut self.remote {
            remote.finish_captures(&self.game);
        }
    }

    /// Whether the assets of the current scene had loaded by the last frame.
    fn scene_is_loaded(&self) -> bool {
        self.assets.is_loaded(self.game.scenes.current_scene())
    }

    /// Loads the assets of the current scene in the background. Returns
    /// whether the scene can run. A headless player has no window to keep
    /// answering, so it waits for them here: a script's frames must not
    /// depend on how long a load takes.
    ///
    /// Every frame from the one that changes the scene to the one that first
    /// shows it counts as loading for the profiler. The first shown frame is as
    /// long as the load makes it, since it sets up what the scene draws.
    fn load_scene_assets(&mut self, headless: bool) -> bool {
        if !self.scene_is_loaded() {
            profiler::mark_scene_load();
        }
        let scene = self.game.scenes.current_scene();
        loop {
            let loaded = self.assets.poll(scene, &self.game.registries);
            if loaded || !headless {
                return loaded;
            }
            std::thread::sleep(LOAD_SLEEP);
        }
    }

    /// Runs one frame and shows the game view, `texture`, over the whole
    /// surface of `ctx` with the HUD on it. Returns whether it did.
    ///
    /// While the assets of a new scene load it shows nothing, and the scene
    /// does not update. Time and the network go on, so a session stays
    /// connected and the scene's first update is one frame long.
    ///
    /// With `is_covered` the pointer is over something in front of the game. The HUD then
    /// has none, so nothing under it lights up. The game still knows where it is.
    pub fn update(&mut self, ctx: &Context, texture: egui::TextureId, is_covered: bool) -> bool {
        let paused = self.state.paused;
        let headless = self.remote.as_ref().is_some_and(PlayerRemote::is_headless);
        let loaded = self.load_scene_assets(headless);
        self.game.resources.steam.run_callbacks();
        if paused {
            self.game.resources.time.hold();
        } else if headless {
            self.game.update_by(HEADLESS_STEP);
        } else {
            self.game.update();
        }
        if !loaded {
            // Nothing asks for the mouse while no scene updates.
            let input = &mut self.game.resources.input;
            input.apply_mouse_capture(ctx, false);
            let hold = if paused {
                AudioHold::Everything
            } else {
                AudioHold::Scene
            };
            self.game.update_audio(UpdatedScene::Current, hold);
            return false;
        }

        let (view, shown) = egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let InnerResponse {
                    inner: response, ..
                } = ui.with_layout(
                    Layout::centered_and_justified(Direction::LeftToRight),
                    |ui| {
                        ui.add(
                            Image::new(ImageSource::Texture(SizedTexture {
                                id: texture,
                                size: ui.available_size(),
                            }))
                            .sense(Sense::click_and_drag()),
                        )
                    },
                );
                // Update gameplay before painting the HUD, so the HUD shows
                // this frame's state. Its clicks reach the next update.
                self.game.prepare_scene(UpdatedScene::Current);
                if !paused {
                    self.update_scene(ui.ctx(), &response);
                }
                let input = &mut self.game.resources.input;
                input.apply_mouse_capture(ui.ctx(), !paused);
                // The update may have changed the scene, whose assets then
                // load before it shows.
                let shown = self.load_scene_assets(headless);
                if shown {
                    self.paint_hud(ui, response.rect, paused, is_covered);
                }
                (response.rect, shown)
            })
            .inner;
        let hold = if paused {
            AudioHold::Everything
        } else {
            AudioHold::Nothing
        };
        self.game.update_audio(UpdatedScene::Current, hold);

        if let Some(remote) = &mut self.remote {
            let started = Instant::now();
            remote.finish_frame(&self.game, view, &mut self.state);
            self.game.resources.time.exclude(started.elapsed());
        }
        shown
    }

    fn update_scene(&mut self, ctx: &Context, view: &Response) {
        let input = &mut self.game.resources.input;
        if let Some(gamepads) = &mut self.gamepads {
            input.set_gamepad(gamepads.read());
        }
        let input = Input::from_ctx(ctx, Some(view), input, true);
        for command in self.game.update_scene(UpdatedScene::Current, &input) {
            match command {
                HostCommand::Quit => {
                    log::info!("Game requested quit; closing the player");
                    self.state.quit = true;
                }
                HostCommand::Fullscreen(fullscreen) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(fullscreen));
                }
            }
        }
    }

    /// Paints the HUD. A paused HUD takes no input, and what the last running
    /// frame's HUD reported stays for the update that follows the pause.
    fn paint_hud(&mut self, ui: &egui::Ui, view: Rect, paused: bool, is_covered: bool) {
        let input = &mut self.game.resources.input;
        let mut hud_input = if paused {
            UiInput::default()
        } else {
            input.hud_input(ui.ctx(), true)
        };
        if is_covered {
            hud_input.pointer_position = None;
        }
        let scene = self.game.scenes.current_scene();
        let events = self.hud.paint(scene, ui.painter(), view, hud_input);
        UiHost::show_cursor(ui.ctx(), self.hud.cursor());
        if !paused {
            input.set_hud_events(events);
        }
    }
}
