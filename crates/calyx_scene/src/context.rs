use crate::audio::{AudioHold, AudioOutput};
use crate::input::Input;
use crate::registries::Registries;
use crate::render::{ParticleSimulation, RenderContext};
use crate::resource::Resources;
use crate::scene::{Scene, SceneManager};

pub use host_command::{HostCommand, HostCommands};

mod host_command;

/// Top-level runtime context used by the game loop.
pub struct GameContext {
    /// The render context and the registries.
    pub registries: Registries,
    /// Loaded scenes and scene switching state.
    pub scenes: SceneManager,
    /// Mutable runtime resources.
    pub resources: Resources,
    /// GPU particle simulation of the scene that updates, which every view of
    /// that scene draws from.
    pub particles: ParticleSimulation,
    /// Makes the sounds of [`Resources::audio`] heard. It is silent until a
    /// host with a window opens an audio device.
    pub audio: AudioOutput,
}

/// Which scene of a [`GameContext`] a frame updates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdatedScene {
    /// The simulation copy, while simulation runs: the editor during play.
    Simulation,
    /// The editor: the simulation copy while it runs, as [`Self::Simulation`].
    /// While play is stopped and `preview_particles` is set, only the edit
    /// scene's particles advance, without [`Scene::update`]: no physics,
    /// scripts or component updates. While play is stopped and it is not set,
    /// the particle simulation releases its systems, so no view draws any.
    /// Paused play advances nothing.
    Editor {
        /// Whether the edit scene's particles simulate while play is stopped.
        preview_particles: bool,
    },
    /// The current scene: the player.
    Current,
}

impl GameContext {
    /// Creates a new game context with default runtime resources.
    pub fn new(registries: Registries) -> Self {
        let mut resources = Resources::default();
        if let Err(error) = resources.input.load_project_action_map(registries.assets()) {
            log::error!("Failed to load the project action map, binding no actions: {error}");
        }
        Self {
            scenes: SceneManager::new(registries.asset_registry().clone()),
            registries,
            resources,
            particles: ParticleSimulation::new(),
            audio: AudioOutput::silent(),
        }
    }

    /// Runs one frame of `target`: [`update_scene`] on that scene with this
    /// context's resources and particle simulation. Does nothing for
    /// [`UpdatedScene::Simulation`] while simulation is paused or stopped;
    /// [`UpdatedScene::Editor`] says what it does then.
    ///
    /// Returns the commands game code issued for the host this frame, in
    /// order, for the host to carry out.
    #[must_use = "the host must handle the commands game code issued"]
    pub fn update_scene(&mut self, target: UpdatedScene, input: &Input) -> Vec<HostCommand> {
        let registries = self.registries.clone();
        let scene = match target {
            UpdatedScene::Simulation => self.scenes.running_simulation_scene_mut(),
            UpdatedScene::Editor { preview_particles } => {
                if !self.scenes.is_simulating() && !self.scenes.has_simulation_scene() {
                    self.preview_edit_scene_particles(
                        preview_particles,
                        registries.render_context(),
                    );
                }
                self.scenes.running_simulation_scene_mut()
            }
            UpdatedScene::Current => Some(self.scenes.current_scene_mut()),
        };
        match scene {
            Some(scene) => update_scene(
                scene,
                &registries,
                &mut self.resources,
                input,
                &mut self.particles,
                registries.render_context(),
            ),
            None => self.resources.host_commands.drain(),
        }
    }

    /// Advances only the edit scene's particles while `preview` is set, and
    /// otherwise releases the particle simulation's systems so no view draws
    /// a stale preview. A stopped play copy's systems are released by the
    /// rebind the next preview frame makes.
    fn preview_edit_scene_particles(&mut self, preview: bool, render_context: &RenderContext) {
        if preview {
            self.particles.simulate(
                self.scenes.simulation_scene(),
                render_context,
                self.resources.time.delta_time(),
            );
        } else if self.particles.scene_id().is_some() {
            self.particles = ParticleSimulation::new();
        }
    }

    /// Prepares `target` for this frame, whether or not it advances:
    /// [`Scene::prepare`], then [`ParticleSimulation::prepare`], which
    /// uploads the curves and gradients edited since the last frame, so a
    /// paused simulation draws them.
    ///
    /// [`UpdatedScene::Simulation`] and [`UpdatedScene::Editor`] prepare the
    /// simulation copy whenever one exists, paused included, and the current
    /// scene otherwise, as the editor shows it. With play stopped that is the
    /// edit scene, so curve and gradient edits reach the edit scene's
    /// preview. The particle prepare acts only on the scene the simulation
    /// is bound to, so the frame after Play or Stop, before the preview or
    /// the play copy rebinds it, prepares no particles.
    pub fn prepare_scene(&mut self, target: UpdatedScene) {
        let scene = match target {
            UpdatedScene::Simulation | UpdatedScene::Editor { .. } => {
                self.scenes.simulation_scene_mut()
            }
            UpdatedScene::Current => self.scenes.current_scene_mut(),
        };
        scene.prepare();
        self.particles
            .prepare(scene, self.registries.render_context());
    }

    /// Plays the sounds game code asked for since the last call, and pauses or
    /// ends those of `target`'s scene with its simulation. The host calls it at
    /// the end of every frame, also one that updated no scene. `hold` is what
    /// the host itself holds.
    pub fn update_audio(&mut self, target: UpdatedScene, hold: AudioHold) {
        let (scene, running) = match target {
            UpdatedScene::Simulation | UpdatedScene::Editor { .. } => (
                self.scenes
                    .has_simulation_scene()
                    .then(|| self.scenes.simulation_scene()),
                self.scenes.is_simulating(),
            ),
            UpdatedScene::Current => (Some(self.scenes.current_scene()), true),
        };
        self.audio.update(
            &mut self.resources.audio,
            &self.registries,
            scene,
            if running { hold } else { AudioHold::Everything },
            self.resources.time.static_delta_time(),
        );
    }

    /// Advances time by the wall clock, then networking and the current
    /// scene's network sync.
    pub fn update(&mut self) {
        self.resources.time.update_time();
        self.update_network();
    }

    /// As [`Self::update`], with `delta` seconds passing whatever the wall
    /// clock says.
    pub fn update_by(&mut self, delta: f64) {
        self.resources.time.advance_by(delta);
        self.update_network();
    }

    fn update_network(&mut self) {
        let Resources { network, time, .. } = &mut self.resources;
        network.update(time);
        let scene = self.scenes.current_scene_mut();
        network.update_scene(scene, &self.registries);
    }
}

/// Runs one frame of `scene`: its physics and component updates, then its
/// particles on the GPU, by the resources' delta time. The particle
/// simulation submits its work before any view draws the frame.
///
/// Returns the [`HostCommand`]s game code issued during the update, in order;
/// each comes back once.
#[must_use = "the host must handle the commands game code issued"]
pub fn update_scene(
    scene: &mut Scene,
    registries: &Registries,
    resources: &mut Resources,
    input: &Input,
    particles: &mut ParticleSimulation,
    render_context: &RenderContext,
) -> Vec<HostCommand> {
    scene.update(registries, resources, input);
    particles.simulate(scene, render_context, resources.time.delta_time());
    resources.host_commands.drain()
}

#[cfg(test)]
mod tests;
