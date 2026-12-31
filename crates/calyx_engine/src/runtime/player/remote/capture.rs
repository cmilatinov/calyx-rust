//! Screenshots of the player's game.

use crate::context::GameContext;
use crate::remote::{no_camera_error, requested_capture_size, CommandError, HudCapture};
use crate::render::{wait_for_skies, SceneRenderer, SceneRendererOptions, TextureReadback};
use crate::runtime::player::switches::RenderSwitches;
use crate::runtime::player::{render_game, renderer_options};
use calyx_remote_protocol::{CaptureTarget, ErrorKind};

/// Renders captures apart from the window. The window's renderer would have
/// to change its size, which replaces the texture the window is about to
/// show, and the window's HUD state must not see the capture.
#[derive(Default)]
pub(super) struct PlayerCapture {
    /// Made for the first capture.
    renderer: Option<SceneRenderer>,
    hud: HudCapture,
}

impl PlayerCapture {
    /// Renders the game as it is now, at the requested `size` or else at
    /// `window`, the size the window shows it at in physical pixels. Returns
    /// the readback of the game view and the HUD that goes over it.
    ///
    /// The game and its HUD are all the window shows, so a capture of the
    /// window is one of the game.
    pub fn take(
        &mut self,
        game: &GameContext,
        target: CaptureTarget,
        size: Option<[u32; 2]>,
        window: Option<(u32, u32)>,
        pixels_per_point: f32,
    ) -> Result<(TextureReadback, Option<image::RgbaImage>), CommandError> {
        if target == CaptureTarget::Viewport {
            return Err((
                ErrorKind::Unsupported,
                "the player has no viewport; capture the game target".to_string(),
            ));
        }
        let render_context = game.registries.render_context();
        let device_limit = render_context.device().limits().max_texture_dimension_2d;
        let size = requested_capture_size(target, size, device_limit)?
            .or(window.filter(|(width, height)| *width > 0 && *height > 0))
            .ok_or_else(|| {
                (
                    ErrorKind::BadRequest,
                    "the window shows nothing to capture; ask for a size".to_string(),
                )
            })?;

        let renderer = match &mut self.renderer {
            Some(renderer) => renderer,
            renderer => {
                let options = SceneRendererOptions {
                    profile_name: "Capture",
                    ..renderer_options()
                };
                let created = SceneRenderer::new(&game.registries, options, size)
                    .map_err(|error| internal(error.to_string()))?;
                renderer.insert(created)
            }
        };
        // The view draws no sky while it still loads. Headless, this capture
        // may be the first view of the scene.
        wait_for_skies(game.scenes.current_scene(), &game.registries);
        // A capture is of the game itself, whatever a developer switched off in the window.
        if !render_game(
            renderer,
            game,
            size,
            size.0 as f32 / size.1 as f32,
            false,
            &RenderSwitches::default(),
        ) {
            return Err(no_camera_error());
        }
        let scene = game.scenes.current_scene();
        let hud = self
            .hud
            .paint(render_context, scene, size, pixels_per_point)
            .map_err(internal)?;
        let readback = renderer
            .submit_scene_texture_readback()
            .ok_or_else(|| internal("the capture has no size".to_string()))?;
        Ok((readback, hud))
    }
}

fn internal(message: String) -> CommandError {
    (ErrorKind::Internal, message)
}
