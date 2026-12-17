//! What the views show and capture: panel rects, picking, the Scene view's
//! G-buffer view and camera, screenshots and the frame profiler.

use std::path::PathBuf;

use calyx_engine::render::GBufferView;
use calyx_remote_protocol::response::{
    PanelRect, PanelRects, PickResponse, QueryPanelsResponse, SetProfilerCaptureResponse,
    SetSceneViewResponse, ViewportCameraResponse,
};
use calyx_remote_protocol::{CaptureTarget, CoordSpace, ErrorKind, PickTarget, SceneView};

use super::{respond, CommandResult};
use crate::remote::runtime::{RemoteRuntime, ResponseSlot};
use crate::EditorApp;

impl EditorApp {
    pub(super) fn remote_query_panels(
        &self,
        ctx: &egui::Context,
        runtime: &RemoteRuntime,
    ) -> QueryPanelsResponse {
        let inner_rect = ctx.input(|input| input.viewport().inner_rect);
        QueryPanelsResponse {
            pixels_per_point: ctx.pixels_per_point(),
            window_inner_rect: inner_rect.map(panel_rect),
            panels: PanelRects {
                game: runtime.last_game_rect.map(panel_rect),
                viewport: runtime.last_viewport_rect.map(panel_rect),
            },
            frame_index: runtime.frame_index,
        }
    }

    pub(super) fn remote_pick(
        &mut self,
        runtime: &RemoteRuntime,
        x: f32,
        y: f32,
        space: CoordSpace,
        target: PickTarget,
    ) -> CommandResult {
        let panel_rect = match target {
            PickTarget::Viewport => runtime.last_viewport_rect,
            PickTarget::Game => runtime.last_game_rect,
        };
        let renderer = match target {
            PickTarget::Viewport => &mut self.state.view.scene_renderer,
            PickTarget::Game => &mut self.state.view.game_renderer,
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
        let scene = self.state.session.game.scenes.simulation_scene();
        respond(PickResponse {
            object: picked.map(|id| id.to_string()),
            name: picked
                .and_then(|id| scene.find(id))
                .map(|go| scene.name(go)),
            pixel: [pixel_x, pixel_y],
        })
    }

    pub(super) fn remote_set_scene_view(&mut self, view: SceneView) -> CommandResult {
        self.state.view.scene_renderer.options_mut().gbuffer_view = match view {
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
        let camera = &mut self.state.view.camera;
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
        runtime: &mut RemoteRuntime,
        slot: &ResponseSlot,
        target: CaptureTarget,
        path: PathBuf,
        size: Option<[u32; 2]>,
    ) -> CommandResult {
        if size.is_some() && target != CaptureTarget::Game {
            return Err((
                ErrorKind::BadRequest,
                "a capture size is only for the game target; use `--target game`".to_string(),
            ));
        }
        match target {
            CaptureTarget::Window => {
                runtime
                    .pending_window_shots
                    .push(crate::remote::runtime::WindowShot {
                        slot: ResponseSlot { ..*slot },
                        path,
                    });
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new((
                    slot.client,
                    slot.request_id,
                ))));
                Ok(None)
            }
            CaptureTarget::Game | CaptureTarget::Viewport => {
                let mut hud = None;
                if target == CaptureTarget::Game {
                    let requested = size.map(|[width, height]| (width, height));
                    let rendered = self.render_game_view_for_capture(ctx, requested)?;
                    // A capture at the Game tab's size stays the render
                    // texture alone; one at a requested size stands in for
                    // the Game tab, so it gets the HUD too.
                    if let Some(size) = rendered.filter(|_| requested.is_some()) {
                        hud = runtime
                            .hud_capture
                            .paint(
                                self.state.session.game.registries.render_context(),
                                self.state.session.game.scenes.simulation_scene(),
                                size,
                                ctx.pixels_per_point(),
                            )
                            .map_err(|message| (ErrorKind::Internal, message))?;
                    }
                }
                let renderer = match target {
                    CaptureTarget::Game => &self.state.view.game_renderer,
                    _ => &self.state.view.scene_renderer,
                };
                let readback = renderer.submit_scene_texture_readback().ok_or_else(|| {
                    (
                        ErrorKind::BadRequest,
                        "render target has no size yet".to_string(),
                    )
                })?;
                runtime.push_texture_shot(ResponseSlot { ..*slot }, path, readback, hud);
                Ok(None)
            }
        }
    }
}

impl EditorApp {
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
        let device_limit = self
            .state
            .session
            .game
            .registries
            .render_context()
            .device()
            .limits()
            .max_texture_dimension_2d;
        let Some(size) = game_capture_size(
            requested,
            Self::game_physical_size(ctx, self.state.view.game_size),
            Self::get_physical_size(ctx, self.state.view.viewport_size),
            Self::get_physical_size(ctx, (1.0, 1.0)),
            MAX_GAME_CAPTURE_DIMENSION.min(device_limit),
        )?
        else {
            return Ok(None);
        };
        let state = self.state.as_mut();
        let scene = state.session.game.scenes.simulation_scene();
        let particles = Some(&state.session.game.particles);
        // Remote commands may have changed the scene since the views last
        // collected its draws this frame.
        state.view.draws.collect(scene);
        if !Self::render_game_view(
            &mut state.view.game_renderer,
            &state.view.draws,
            scene,
            particles,
            size,
        ) {
            return Err((
                ErrorKind::BadRequest,
                "the scene has no enabled camera to render the game view from".to_string(),
            ));
        }
        Ok(Some(size))
    }
}

/// The largest width or height a game capture renders at, unless the GPU's
/// texture limit is lower.
const MAX_GAME_CAPTURE_DIMENSION: u32 = 8192;

/// The size to render the game view at for a capture: the `requested` size,
/// which must have 2 to `max_dimension` pixels on each side. Without one,
/// from the physical sizes of the Game panel, the Scene viewport and the
/// window: `None` when the Game panel has a size, so the game view is
/// already rendered each frame, else the Scene viewport's size, which the
/// Game tab shares by default, or the window's.
fn game_capture_size(
    requested: Option<(u32, u32)>,
    game_panel: (u32, u32),
    viewport: (u32, u32),
    window: (u32, u32),
    max_dimension: u32,
) -> Result<Option<(u32, u32)>, (ErrorKind, String)> {
    if let Some((width, height)) = requested {
        let in_range = |side: u32| (2..=max_dimension).contains(&side);
        if !in_range(width) || !in_range(height) {
            return Err((
                ErrorKind::BadRequest,
                format!(
                    "cannot capture the game view at {width}x{height}: width and height must each be 2 to {max_dimension} pixels"
                ),
            ));
        }
        return Ok(Some((width, height)));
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
    runtime: &mut RemoteRuntime,
    slot: &ResponseSlot,
    frames: u32,
) -> CommandResult {
    if !calyx_engine::profiler::COMPILED_IN {
        return Err((
            ErrorKind::BadRequest,
            "this editor was built with --cfg calyx_no_profiling".to_string(),
        ));
    }
    runtime.push_profile_read(ResponseSlot { ..*slot }, frames)?;
    Ok(None)
}

#[cfg(test)]
mod tests;
