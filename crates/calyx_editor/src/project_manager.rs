//! The open project: its `project.toml`, the scene it plays, and its
//! assembly, which [`build`] builds, [`shadow_copy`] copies and [`loader`]
//! loads.

use std::path::{Path, PathBuf};

use calyx_engine::core::Shared;
use calyx_engine::error::BoxedError;
use calyx_engine::registries::Registries;
use calyx_engine::scene::{Scene, SceneManager};
use calyx_project::{Project, RuntimeSettings};
use rusty_pool::JoinHandle;

use self::build::{assembly_artifact_path, assembly_build_target_dir, assembly_profile};
use self::build::{build_and_snapshot, predates_editor, AssemblyBuildQueue};
pub use self::build::{cargo_build_args, AssemblyLoad};
use self::loader::LoadedAssembly;
use self::shadow_copy::{remove_stale_shadow_copies_of, shadow_copy_assembly};
use crate::background::Background;
use crate::task_id::TaskId;

mod build;
mod loader;
mod shadow_copy;

pub struct ProjectManager {
    /// The open project, shared with the editor state that reads and edits
    /// its settings, such as the inspector's pinned components. Its root
    /// directory is the canonical project path.
    current_project: Shared<Project>,
    registries: Registries,
    background: Shared<Background>,
    builds: AssemblyBuildQueue,
    // Keep the dynamic assembly after the registries in field order so
    // plugin-backed trait objects and scene components drop before the library
    // is unloaded during editor shutdown.
    assembly: Option<LoadedAssembly>,
}

impl ProjectManager {
    pub fn new(
        registries: Registries,
        project_directory: impl Into<PathBuf>,
        background: Shared<Background>,
    ) -> Result<Self, BoxedError> {
        let project_directory = dunce::canonicalize(project_directory.into()).map_err(Box::new)?;
        log::info!("Loading project from {}", project_directory.display());
        let project = Project::load(project_directory)?;
        Ok(Self::with_project(registries, project, background))
    }

    fn with_project(
        registries: Registries,
        project: Project,
        background: Shared<Background>,
    ) -> Self {
        Self {
            current_project: Shared::new(project),
            registries,
            background,
            builds: AssemblyBuildQueue::new(),
            assembly: None,
        }
    }

    /// A manager of `project` whose assembly counts as loaded, for tests
    /// that open scenes and prefabs.
    #[cfg(test)]
    pub(crate) fn loaded_for_tests(
        registries: Registries,
        project: Project,
        background: Shared<Background>,
    ) -> Self {
        let mut manager = Self::with_project(registries, project, background);
        manager.assembly = Some(LoadedAssembly::this_process());
        manager
    }

    /// The open project.
    pub fn current_project(&self) -> &Shared<Project> {
        &self.current_project
    }

    /// Returns the runtime defaults declared by the current project.
    pub fn runtime_settings(&self) -> RuntimeSettings {
        self.current_project.read().runtime().clone()
    }

    /// Starts the shared runtime from `scene`, or else from the scene open
    /// in the editor, unsaved edits included.
    ///
    /// The project's startup scene is for the standalone player; the editor
    /// plays what it is editing.
    pub fn start_simulation(
        &self,
        scenes: &mut SceneManager,
        scene: Option<PathBuf>,
    ) -> Result<Option<PathBuf>, BoxedError> {
        if scenes.has_simulation_scene() {
            scenes.start_simulation();
            return Ok(None);
        }
        let Some(path) = scene else {
            scenes.start_simulation();
            return Ok(None);
        };
        if scene_is_current(scenes, &path) {
            scenes.start_simulation();
            return Ok(Some(path));
        }
        let scene = self
            .registries
            .assets()
            .reload_by_path::<Scene>(&path)
            .map_err(Box::new)?;
        scenes.start_simulation_from_scene(scene.readonly());
        Ok(Some(path))
    }

    /// The open project's name.
    pub fn project_name(&self) -> String {
        self.current_project.read().name().clone()
    }

    fn root_project_dir(&self) -> PathBuf {
        self.current_project.read().root_directory().clone()
    }

    /// Builds the project assembly on the background pool.
    ///
    /// The task only runs cargo and reports the library path; the UI thread
    /// loads it from [`Self::load_build`].
    pub fn build_assemblies(&self) -> JoinHandle<()> {
        let root = self.root_project_dir();
        let lib_name = self.assembly_lib_name();
        let target_dir = assembly_build_target_dir();
        let reporter = self.builds.reporter();
        self.background.write().execute(TaskId::Build, move || {
            let outcome = build_and_snapshot(&root, &lib_name, &target_dir);
            // The receiver only goes away with the project manager.
            let _ = reporter.send(outcome);
        })
    }

    /// Takes the next assembly reported by a finished background build, for
    /// [`Self::load_build`].
    ///
    /// Call once per frame on the UI thread so the library swap and type
    /// re-registration never race with code using the plugin's types.
    pub fn completed_build(&mut self) -> Option<AssemblyLoad> {
        let assembly_loaded = self.assemblies_loaded();
        self.builds.next_load(assembly_loaded)
    }

    /// Loads an assembly [`Self::completed_build`] returned, rebuilding the
    /// scenes `scenes` reaches through its types.
    pub fn load_build(&mut self, load: AssemblyLoad, scenes: &mut SceneManager) -> bool {
        match load {
            AssemblyLoad::Snapshot(target) => self.load_shadow_copy(&target, scenes),
            AssemblyLoad::Source(source) => self.load_assembly(&source, scenes),
        }
    }

    pub fn load_existing_assemblies(&mut self, scenes: &mut SceneManager) -> bool {
        let source = self.assembly_source_path();
        if !source.exists() {
            log::info!("No project assembly found at {}", source.display());
            return false;
        }
        if predates_editor(&source) {
            log::info!(
                "Project assembly {} is older than the editor, so it may be built against \
                 another engine; rebuilding it instead of loading it",
                source.display()
            );
            return false;
        }
        log::info!("Loading existing project assembly: {}", source.display());
        self.load_assembly(&source, scenes)
    }

    fn assembly_source_path(&self) -> PathBuf {
        assembly_artifact_path(
            &assembly_build_target_dir(),
            assembly_profile(),
            &self.assembly_lib_name(),
        )
    }

    /// The crate name of the project assembly, which names its library file.
    fn assembly_lib_name(&self) -> String {
        self.current_project.read().assembly_lib_name()
    }

    fn load_assembly(&mut self, source: &Path, scenes: &mut SceneManager) -> bool {
        log::trace!("Loading project assembly from {}", source.display());
        let target = match shadow_copy_assembly(source, &self.project_name()) {
            Ok(target) => target,
            Err(err) => {
                log::error!(
                    "Failed to prepare project assembly {}: {err}",
                    source.display()
                );
                return false;
            }
        };
        self.load_shadow_copy(&target, scenes)
    }

    /// Loads a shadow copy prepared by [`shadow_copy_assembly`], replacing the
    /// loaded assembly, if any, and rebuilding the scenes `scenes` reaches
    /// through the new assembly's types.
    fn load_shadow_copy(&mut self, target: &Path, scenes: &mut SceneManager) -> bool {
        // SAFETY: the shadow copy is a project assembly the editor built,
        // whose `plugin_main` has the `PluginMain` signature.
        let (assembly, plugin_main) = match unsafe { LoadedAssembly::open(target) } {
            Ok(opened) => opened,
            Err(err) => {
                log::error!("{err}");
                return false;
            }
        };
        // Open scenes hold storages and registrations hold trait objects
        // whose code is in the loaded assembly, so take both apart while it
        // is still loaded: the scenes here, the registrations as the reload
        // replaces them.
        let suspended = self.assemblies_loaded().then(|| scenes.suspend_scenes());
        let project_name = self.project_name();
        log::info!(
            "Loading plugin type registrations from crate {project_name} ({})",
            target.display()
        );
        self.registries.reload_types(|registry| {
            loader::register_types(registry, plugin_main, target, &project_name)
        });
        // Replacing the previous assembly unloads it, so its shadow copy is
        // no longer in use.
        self.assembly = Some(assembly);
        remove_stale_shadow_copies_of(target);
        if let Some(suspended) = suspended {
            scenes.resume_scenes(suspended);
            log::info!("Rebuilt open scenes through the reloaded project assembly");
        }
        log::info!("Project assemblies loaded");
        true
    }

    /// Whether a project assembly is loaded, without which project
    /// components would be dropped from an opened scene or prefab.
    pub fn assemblies_loaded(&self) -> bool {
        self.assembly.is_some()
    }
}

fn scene_is_current(scenes: &SceneManager, scene: &Path) -> bool {
    scene_paths_match(scenes.current_scene_meta().file.as_deref(), scene)
}

fn scene_paths_match(current_scene: Option<&Path>, scene: &Path) -> bool {
    let Some(current_scene) = current_scene else {
        return false;
    };
    current_scene == scene
        || matches!(
            (dunce::canonicalize(current_scene), dunce::canonicalize(scene)),
            (Ok(current_scene), Ok(scene)) if current_scene == scene
        )
}

#[cfg(test)]
mod tests;
