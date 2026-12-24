//! Loading a project's game before it starts, on the window's thread or off
//! it.

use super::renderer_options;
use super::{player_scene, SCENE_ENV};
use crate::assets::{AssetFiles, AssetHandle};
use crate::audio::Volumes;
use crate::context::GameContext;
use crate::error::{BoxedError, DynError};
use crate::plugin::PluginMain;
use crate::registries::Registries;
use crate::render::{RenderContext, SceneRenderer};
use crate::scene::Scene;
use crate::steam::Steam;
use calyx_project::Project;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;

/// What a game is loaded from.
pub(super) struct GameSource {
    files: AssetFiles,
    scene: PathBuf,
    volumes: Volumes,
    plugin_main: PluginMain,
}

impl GameSource {
    /// The game of `project`, whose assets are in `files`, with the types
    /// `plugin_main` registers, opening the scene the player opens.
    pub fn new(
        project: &Project,
        files: AssetFiles,
        plugin_main: PluginMain,
    ) -> Result<Self, BoxedError> {
        let scene = player_scene(project, std::env::var_os(SCENE_ENV).as_deref())
            .ok_or("the project does not configure a startup scene")?;
        Ok(Self {
            scene: files.project_file(project, &scene),
            volumes: project.runtime().volume.into(),
            files,
            plugin_main,
        })
    }

    pub fn load(self, render_context: RenderContext) -> Result<LoadedGame, BoxedError> {
        let registries = Registries::new(Arc::new(render_context), self.files)?;
        registries.reload_types(|types| (self.plugin_main)(types));
        let scene = registries
            .assets()
            .load_by_path::<Scene>(&self.scene)
            .map_err(|error| {
                format!(
                    "Failed to load startup scene '{}': {error}",
                    self.scene.display()
                )
            })?;
        Ok(LoadedGame {
            registries,
            scene,
            volumes: self.volumes,
        })
    }
}

/// A game's types and first scene, without the assets the scene refers to.
pub(super) struct LoadedGame {
    registries: Registries,
    scene: AssetHandle<Scene>,
    volumes: Volumes,
}

impl LoadedGame {
    /// Starts the scene.
    pub fn start(self, steam: Steam) -> GameContext {
        let mut game = GameContext::new(self.registries);
        game.resources.steam = steam;
        game.resources.audio.volumes = self.volumes;
        game.scenes.load_scene(self.scene.readonly());
        game.scenes.current_scene_mut().start();
        game
    }
}

type LoadResult = Result<(LoadedGame, SceneRenderer), Box<DynError>>;

/// A game loading on its own thread, so its window opens first and keeps
/// answering.
pub(super) struct Startup {
    thread: JoinHandle<LoadResult>,
}

impl Startup {
    /// Starts loading `source`, and a renderer for a view of `size` pixels.
    pub fn begin(
        source: GameSource,
        render_context: RenderContext,
        size: (u32, u32),
    ) -> std::io::Result<Self> {
        let thread = std::thread::Builder::new()
            .name("game-startup".into())
            .spawn(move || {
                let game = source.load(render_context)?;
                let renderer = SceneRenderer::new(&game.registries, renderer_options(), size)?;
                Ok((game, renderer))
            })?;
        Ok(Self { thread })
    }

    pub fn is_finished(&self) -> bool {
        self.thread.is_finished()
    }

    /// The loaded game. Waits for it unless [`Self::is_finished`].
    pub fn finish(self) -> LoadResult {
        self.thread
            .join()
            .unwrap_or_else(|_| Err("loading the game panicked".into()))
    }
}

#[cfg(test)]
mod tests;
