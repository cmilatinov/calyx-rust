use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

use calyx_engine::remote::{ClientId, CommandError, HudCapture, RemoteRuntime, ResponseSlot};
use calyx_engine::render::RenderContext;
use calyx_remote_protocol::response::PackageResponse;
use calyx_remote_protocol::ErrorKind;

/// A `package` command waiting for the background executor to finish packaging
/// the project: the package's folder or the packager's error.
struct PendingPackage {
    slot: ResponseSlot,
    result: Receiver<Result<PathBuf, String>>,
}

/// A full-window screenshot in flight, matched against
/// [`egui::Event::Screenshot`] by the request id stored in the viewport
/// command's user data.
pub struct WindowShot {
    pub slot: ResponseSlot,
    pub path: PathBuf,
}

/// Main-thread state of the editor's remote control, owned by the editor app:
/// the engine's runtime, and what only the editor's commands need.
pub struct EditorRemote {
    pub runtime: RemoteRuntime,
    /// Packages being made, polled at the end of every frame.
    packages: Vec<PendingPackage>,
    /// Full-window screenshots awaiting their `Event::Screenshot`.
    pub pending_window_shots: Vec<WindowShot>,
    /// Game panel image rect (egui points) captured at the end of the last
    /// frame the Game tab was visible.
    pub last_game_rect: Option<egui::Rect>,
    /// Viewport panel image rect captured the same way.
    pub last_viewport_rect: Option<egui::Rect>,
    /// Paints the HUD of game captures taken at a requested size.
    pub hud_capture: HudCapture,
}

impl EditorRemote {
    pub fn new(runtime: RemoteRuntime) -> Self {
        Self {
            runtime,
            packages: Vec::new(),
            pending_window_shots: Vec::new(),
            last_game_rect: None,
            last_viewport_rect: None,
            hud_capture: HudCapture::default(),
        }
    }

    /// Drops every pending operation belonging to a disconnected client.
    /// Returns `true` when one of them was a step, as
    /// [`RemoteRuntime::drop_client`] does.
    pub fn drop_client(&mut self, client: ClientId) -> bool {
        self.packages
            .retain(|package| package.slot.client != client);
        self.pending_window_shots
            .retain(|shot| shot.slot.client != client);
        self.runtime.drop_client(client)
    }

    /// Answers `slot` once the background executor sends what packaging the
    /// project gave.
    pub fn push_package(&mut self, slot: ResponseSlot, result: Receiver<Result<PathBuf, String>>) {
        self.packages.push(PendingPackage { slot, result });
    }

    /// Polls all deferred operations at the end of a frame. `simulated` tells
    /// whether the scene simulation advanced this frame. Returns `true` when a
    /// `step_frames` operation just finished and simulation should pause.
    pub fn poll_pending(&mut self, render_context: &RenderContext, simulated: bool) -> bool {
        let mut index = 0;
        while index < self.packages.len() {
            let result = match self.packages[index].result.try_recv() {
                Ok(packaged) => package_response(packaged),
                Err(TryRecvError::Disconnected) => {
                    Err((ErrorKind::Internal, "packaging stopped early".to_string()))
                }
                Err(TryRecvError::Empty) => {
                    index += 1;
                    continue;
                }
            };
            let package = self.packages.swap_remove(index);
            self.runtime.answer(&package.slot, result.map(Some));
        }

        self.runtime.poll_pending(render_context, simulated)
    }
}

fn package_response(packaged: Result<PathBuf, String>) -> Result<serde_json::Value, CommandError> {
    let path = packaged.map_err(|message| (ErrorKind::BadRequest, message))?;
    serde_json::to_value(PackageResponse {
        path: path.display().to_string(),
    })
    .map_err(|error| (ErrorKind::Internal, error.to_string()))
}

/// Converts an egui screenshot into an owned RGBA image.
pub fn color_image_to_rgba(image: &egui::ColorImage) -> Option<image::RgbaImage> {
    let [width, height] = image.size;
    let mut pixels = Vec::with_capacity(width * height * 4);
    for color in &image.pixels {
        pixels.extend_from_slice(&color.to_array());
    }
    image::RgbaImage::from_raw(width as u32, height as u32, pixels)
}

#[cfg(test)]
pub(crate) mod tests;
