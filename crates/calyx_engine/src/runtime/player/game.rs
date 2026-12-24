//! One frame of the player's game: remote commands, the scene update and the
//! HUD. It draws into whatever egui pass it is given, so it needs no window.

use super::remote::PlayerRemote;
use crate::context::{GameContext, UpdatedScene};
use crate::input::{GamepadReader, Input};
use crate::runtime::HostCommand;
use crate::scene::SceneHud;
use crate::ui::UiInput;
use egui::load::SizedTexture;
use egui::{Context, Direction, Image, ImageSource, InnerResponse, Layout, Rect, Response, Sense};
use std::time::Instant;

/// The time every frame of a headless player advances the game by, in seconds.
pub(super) const HEADLESS_STEP: f64 = 1.0 / 60.0;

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
    pub fn new(game: GameContext, remote: Option<PlayerRemote>) -> Self {
        let headless = remote.as_ref().is_some_and(PlayerRemote::is_headless);
        Self {
            game,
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

    /// Adds the input a remote client scheduled for this frame. Runs before
    /// the frame's egui pass begins.
    pub fn inject_input(&mut self, raw_input: &mut egui::RawInput) {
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
    /// `step_frames` applies to that frame.
    pub fn run_commands(&mut self, ctx: &Context) {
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

    /// Runs one frame and shows the game view, `texture`, over the whole
    /// surface of `ctx` with the HUD on it. Returns the rect of the view.
    pub fn update(&mut self, ctx: &Context, texture: egui::TextureId) -> Rect {
        let paused = self.state.paused;
        self.game.resources.steam.run_callbacks();
        if paused {
            self.game.resources.time.hold();
        } else if self.remote.as_ref().is_some_and(PlayerRemote::is_headless) {
            self.game.update_by(HEADLESS_STEP);
        } else {
            self.game.update();
        }

        let view = egui::CentralPanel::default()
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
                self.paint_hud(ui, response.rect, paused);
                response.rect
            })
            .inner;

        if let Some(remote) = &mut self.remote {
            let started = Instant::now();
            remote.finish_frame(&self.game, view, &mut self.state);
            self.game.resources.time.exclude(started.elapsed());
        }
        view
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
            }
        }
    }

    /// Paints the HUD. A paused HUD takes no input, and what the last running
    /// frame's HUD reported stays for the update that follows the pause.
    fn paint_hud(&mut self, ui: &egui::Ui, view: Rect, paused: bool) {
        let input = &mut self.game.resources.input;
        let hud_input = if paused {
            UiInput::default()
        } else {
            input.hud_input(SceneHud::input(ui.ctx()))
        };
        let scene = self.game.scenes.current_scene();
        let events = self.hud.paint(scene, ui.painter(), view, hud_input);
        if !paused {
            input.set_hud_events(events);
        }
    }
}
