//! What the views show and capture: panel rects, picking, the Scene view's
//! G-buffer view and camera, screenshots and the frame profiler.

use std::path::PathBuf;

use calyx_engine::context::UpdatedScene;
use calyx_engine::remote::{no_camera_error, requested_capture_size, ResponseSlot};
use calyx_engine::render::{wait_for_skies, GBufferView};
use calyx_remote_protocol::response::{
    PanelRect, PanelRects, PickResponse, QueryPanelsResponse, SetProfilerCaptureResponse,
    SetSceneViewResponse, ViewportCameraResponse,
};
use calyx_remote_protocol::{CaptureTarget, CoordSpace, ErrorKind, PickTarget, SceneView};

use super::{respond, CommandResult};
use crate::remote::runtime::{EditorRemote, WindowShot};
use crate::EditorAppState;

impl EditorAppState {
    pub(super) fn remote_query_panels(
        &self,
        ctx: &egui::Context,
        remote: &EditorRemote,
    ) -> QueryPanelsResponse {
        let inner_rect = ctx.input(|input| input.viewport().inner_rect);
        QueryPanelsResponse {
            pixels_per_point: ctx.pixels_per_point(),
            window_inner_rect: inner_rect.map(panel_rect),
            panels: PanelRects {
                game: remote.last_game_rect.map(panel_rect),
                viewport: remote.last_viewport_rect.map(panel_rect),
            },
            frame_index: remote.runtime.frame_index,
        }
    }

    pub(super) fn remote_pick(
        &mut self,
        ctx: &egui::Context,
        remote: &EditorRemote,
        x: f32,
        y: f32,
        space: CoordSpace,
        target: PickTarget,
    ) -> CommandResult {
        if self.session.headless {
            match target {
                PickTarget::Viewport => self.render_scene_view_for_capture(ctx),
                PickTarget::Game => {
                    self.render_game_view_for_capture(ctx, None)?;
                }
            }
        }
        let panel_rect = match target {
            PickTarget::Viewport => remote.last_viewport_rect,
            PickTarget::Game => remote.last_game_rect,
        };
        let renderer = match target {
            PickTarget::Viewport => &mut self.view.scene_renderer,
            PickTarget::Game => &mut self.view.game_renderer,
        };
        let (width, height) = renderer.scene_texture_size();
        if width == 0 || height == 0 {
            return Err((ErrorKind::BadRequest, "render target has no size".into()));
        }
        let (norm_x, norm_y) = match space {
            CoordSpace::Window => {
                let Some(rect) = panel_rect else {
                    return Err((
                        ErrorKind::BadRequest,
                        "panel rect unknown; is the tab visible?".into(),
                    ));
                };
                (
                    (x - rect.left()) / rect.width(),
                    (y - rect.top()) / rect.height(),
                )
            }
            CoordSpace::Game | CoordSpace::Viewport => (x, y),
        };
        let pixel_x = (norm_x.clamp(0.0, 0.999_999) * width as f32).floor() as u32;
        let pixel_y = (norm_y.clamp(0.0, 0.999_999) * height as f32).floor() as u32;
        let picked = renderer.pick_game_object(pixel_x, pixel_y);
        let scene = self.session.game.scenes.simulation_scene();
        respond(PickResponse {
            object: picked.map(|id| id.to_string()),
            name: picked
                .and_then(|id| scene.find(id))
                .map(|go| scene.name(go)),
            pixel: [pixel_x, pixel_y],
        })
    }

    pub(super) fn remote_set_scene_view(&mut self, view: SceneView) -> CommandResult {
        self.view.gbuffer_view = match view {
            SceneView::Lit => None,
            SceneView::Albedo => Some(GBufferView::Albedo),
            SceneView::Normals => Some(GBufferView::Normals),
            SceneView::Material => Some(GBufferView::Material),
            SceneView::Emissive => Some(GBufferView::Emissive),
        };
        respond(SetSceneViewResponse { view })
    }

    pub(super) fn remote_viewport_camera(
        &mut self,
        position: Option<[f32; 3]>,
        look_at: Option<[f32; 3]>,
    ) -> CommandResult {
        let camera = &mut self.view.camera;
        if let Some([x, y, z]) = position {
            camera.transform.position = nalgebra_glm::vec3(x, y, z);
        }
        if let Some([x, y, z]) = look_at {
            if !camera.look_at(&nalgebra_glm::vec3(x, y, z)) {
                return Err((
                    ErrorKind::BadRequest,
                    "look_at is the camera's own position".into(),
                ));
            }
        }
        let transform = &camera.transform;
        let forward = transform.forward();
        respond(ViewportCameraResponse {
            position: [
                transform.position.x,
                transform.position.y,
                transform.position.z,
            ],
            forward: [forward.x, forward.y, forward.z],
        })
    }

    pub(super) fn remote_screenshot(
        &mut self,
        ctx: &egui::Context,
        remote: &mut EditorRemote,
        slot: &ResponseSlot,
        target: CaptureTarget,
        path: PathBuf,
        size: Option<[u32; 2]>,
    ) -> CommandResult {
        let device = self.session.game.registries.render_context().device();
        let device_limit = device.limits().max_texture_dimension_2d;
        let requested = requested_capture_size(target, size, device_limit)?;
        match target {
            CaptureTarget::Window if self.session.headless => Err((
                ErrorKind::Unsupported,
                "a headless editor has no window to capture; capture it with a windowed editor, \
                 or use the viewport or game target"
                    .to_string(),
            )),
            CaptureTarget::Window => {
                remote
                    .pending_window_shots
                    .push(WindowShot { slot: *slot, path });
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new((
                    slot.client,
                    slot.request_id,
                ))));
                Ok(None)
            }
            CaptureTarget::Game | CaptureTarget::Viewport => {
                let headless = self.session.headless;
                if headless && target == CaptureTarget::Viewport {
                    self.render_scene_view_for_capture(ctx);
                }
                let mut hud = None;
                if target == CaptureTarget::Game {
                    let rendered = self.render_game_view_for_capture(ctx, requested)?;
                    // A capture at the Game tab's size stays the render
                    // texture alone; one at a requested size, or without a
                    // window, stands in for the Game tab, so it gets the HUD
                    // too.
                    if let Some(size) = rendered.filter(|_| requested.is_some() || headless) {
                        hud = remote
                            .hud_capture
                            .paint(
                                self.session.game.registries.render_context(),
                                self.session.game.scenes.simulation_scene(),
                                size,
                                ctx.pixels_per_point(),
                            )
                            .map_err(|message| (ErrorKind::Internal, message))?;
                    }
                }
                let renderer = match target {
                    CaptureTarget::Game => &self.view.game_renderer,
                    _ => &self.view.scene_renderer,
                };
                let readback = renderer.submit_scene_texture_readback().ok_or_else(|| {
                    (
                        ErrorKind::BadRequest,
                        "render target has no size yet".to_string(),
                    )
                })?;
                remote.runtime.save_texture_shot(slot, path, readback, hud)
            }
        }
    }
}

impl EditorAppState {
    /// Readies the scene for a capture of a headless editor, which runs no
    /// frame between commands: waits for its skies, and applies the last
    /// commands' edits to the collider outlines and the particles' colors and
    /// sizes, without advancing anything.
    fn prepare_headless_capture(&mut self) {
        let preview_particles = self.view.preview_particles;
        let game = &mut self.session.game;
        wait_for_skies(game.scenes.simulation_scene(), &game.registries);
        if game.scenes.has_simulation_scene() {
            // Preparing the play copy would delete the objects the game
            // queued for its next frame, so a capture would change the game.
            let scene = game.scenes.simulation_scene();
            game.particles
                .prepare(scene, game.registries.render_context());
        } else {
            game.prepare_scene(UpdatedScene::Editor { preview_particles });
        }
    }

    /// Renders the scene view of a headless editor as the last command left
    /// it.
    fn render_scene_view_for_capture(&mut self, ctx: &egui::Context) {
        self.prepare_headless_capture();
        self.render_scene_view(ctx);
        self.render_view_outline();
    }

    /// Renders the game view now at the `requested` size, or, without one,
    /// when the Game tab has not been laid out since the editor started, so
    /// a game capture works without the tab. Once the tab has been shown, the
    /// game view is rendered every frame at its size, whether the tab is
    /// active or not. The views render after remote commands, so the tab
    /// never shows a view rendered here at a requested size. Returns the size
    /// rendered at, or `None` when the view rendered for the tab is current.
    fn render_game_view_for_capture(
        &mut self,
        ctx: &egui::Context,
        requested: Option<(u32, u32)>,
    ) -> Result<Option<(u32, u32)>, (ErrorKind, String)> {
        let Some(size) = game_capture_size(
            requested,
            Self::game_physical_size(ctx, self.view.game_size),
            Self::get_physical_size(ctx, self.view.viewport_size),
            Self::get_physical_size(ctx, (1.0, 1.0)),
        )?
        else {
            return Ok(None);
        };
        if self.session.headless {
            self.prepare_headless_capture();
        }
        let Self { session, view, .. } = self;
        let scene = session.game.scenes.simulation_scene();
        let particles = Some(&session.game.particles);
        // Remote commands may have changed the scene since the views last
        // collected its draws this frame.
        view.draws.collect(scene);
        if !Self::render_game_view(&mut view.game_renderer, &view.draws, scene, particles, size) {
            return Err(no_camera_error());
        }
        Ok(Some(size))
    }
}

/// The size to render the game view at for a capture: the `requested` size,
/// or, without one, from the physical sizes of the Game panel, the Scene
/// viewport and the window: `None` when the Game panel has a size, so the game
/// view is already rendered each frame, else the Scene viewport's size, which
/// the Game tab shares by default, or the window's.
fn game_capture_size(
    requested: Option<(u32, u32)>,
    game_panel: (u32, u32),
    viewport: (u32, u32),
    window: (u32, u32),
) -> Result<Option<(u32, u32)>, (ErrorKind, String)> {
    if requested.is_some() {
        return Ok(requested);
    }
    let renderable = |(width, height): (u32, u32)| width > 1 && height > 1;
    if renderable(game_panel) {
        return Ok(None);
    }
    [viewport, window]
        .into_iter()
        .find(|size| renderable(*size))
        .map(Some)
        .ok_or_else(|| {
            (
                ErrorKind::BadRequest,
                "the game view has no size to render at yet; run `calyx_ctl focus-game`, then `calyx_ctl wait --frames 2`, and capture again"
                    .to_string(),
            )
        })
}

fn panel_rect(rect: egui::Rect) -> PanelRect {
    PanelRect {
        min: [rect.min.x, rect.min.y],
        max: [rect.max.x, rect.max.y],
        size: [rect.width(), rect.height()],
    }
}

pub(super) fn set_profiler_capture(enabled: bool) -> CommandResult {
    calyx_engine::profiler::set_capture(enabled);
    respond(SetProfilerCaptureResponse { capturing: enabled })
}

pub(super) fn read_profile(
    remote: &mut EditorRemote,
    slot: &ResponseSlot,
    frames: u32,
) -> CommandResult {
    if !calyx_engine::profiler::COMPILED_IN {
        return Err((
            ErrorKind::BadRequest,
            "this editor was built with --cfg calyx_no_profiling".to_string(),
        ));
    }
    remote.push_profile_read(*slot, frames)?;
    Ok(None)
}

#[cfg(test)]
mod tests;
