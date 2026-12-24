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

/// The game a player runs, with what its frames carry over to the next.
pub(super) struct PlayerGame {
    game: GameContext,
    hud: SceneHud,
    gamepads: GamepadReader,
    /// Whether a remote client paused the game. Time, the network, the scene
    /// and its input then hold still, while the frames go on.
    paused: bool,
    remote: Option<PlayerRemote>,
}

impl PlayerGame {
    /// Runs the current scene of `game`, controlled through `remote` when it
    /// is given.
    pub fn new(game: GameContext, remote: Option<PlayerRemote>) -> Self {
        Self {
            game,
            hud: SceneHud::default(),
            gamepads: GamepadReader::new(),
            paused: false,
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

    /// Runs one frame and shows the game view, `texture`, over the whole
    /// surface of `ctx` with the HUD on it. Returns the rect of the view.
    pub fn update(&mut self, ctx: &Context, texture: egui::TextureId) -> Rect {
        if let Some(remote) = &mut self.remote {
            let started = Instant::now();
            remote.run_commands(ctx, &self.game, &mut self.paused);
            // A capture can take long, and no game time passes meanwhile.
            self.game.resources.time.exclude(started.elapsed());
        }
        let paused = self.paused;
        self.game.resources.steam.run_callbacks();
        if paused {
            self.game.resources.time.hold();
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
            remote.finish_frame(&self.game, view, &mut self.paused);
            self.game.resources.time.exclude(started.elapsed());
        }
        view
    }

    fn update_scene(&mut self, ctx: &Context, view: &Response) {
        let input = &mut self.game.resources.input;
        input.set_gamepad(self.gamepads.read());
        let input = Input::from_ctx(ctx, Some(view), input, true);
        for command in self.game.update_scene(UpdatedScene::Current, &input) {
            match command {
                HostCommand::Quit => {
                    log::info!("Game requested quit; closing the player");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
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
