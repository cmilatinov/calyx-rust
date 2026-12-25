use std::collections::HashMap;
use std::sync::Arc;
use std::thread::JoinHandle;

use legion::Entity;
use uuid::Uuid;

use crate::navigation::build::{BuildInput, StillCollider};
use crate::navigation::{ComponentNavMeshSurface, GenerateError, NavMesh};
use crate::physics::MeshShapes;
use crate::scene::{GameObject, Scene};

/// A scene's navigation meshes.
#[derive(Default)]
pub(crate) struct NavigationContext {
    /// Each surface's mesh in a started scene, or `None` when it could not be
    /// generated.
    meshes: HashMap<Entity, Option<Arc<NavMesh>>>,
    /// The mesh of the surface selected in the editor, in a scene that has not
    /// started.
    preview: Option<Preview>,
    shapes: MeshShapes,
}

struct Preview {
    object: Entity,
    /// What `mesh` is generated from, or will be once `build` is done.
    input: BuildInput,
    mesh: Option<Arc<NavMesh>>,
    build: Option<JoinHandle<Result<NavMesh, GenerateError>>>,
    has_failed: bool,
}

impl Scene {
    /// The mesh of the navigation surface on `object`. `None` when the object
    /// has no surface, when its mesh could not be generated, and before the
    /// scene starts, except for the one [`Self::preview_nav_mesh`] made.
    pub fn nav_mesh(&self, object: GameObject) -> Option<Arc<NavMesh>> {
        let context = self.navigation();
        let preview = || {
            context
                .preview
                .as_ref()
                .filter(|preview| preview.object == object.entity())?
                .mesh
                .clone()
        };
        match context.meshes.get(&object.entity()) {
            Some(mesh) => mesh.clone(),
            None => preview(),
        }
    }

    /// Generates the mesh of the surface on the object `selected`, for the
    /// editor to show in a scene that has not started. Call it every frame: it
    /// generates the mesh again when the surface or its colliders change, and
    /// drops it when another object is selected.
    ///
    /// The mesh is generated on another thread and shows up in a later call.
    /// With `wait`, this call waits for it.
    pub fn preview_nav_mesh(&mut self, selected: Option<Uuid>, wait: bool) {
        let object = selected
            .filter(|_| !self.started)
            .and_then(|id| self.find(id))
            .filter(|&object| self.has::<ComponentNavMeshSurface>(object));
        let Some(object) = object else {
            self.navigation_mut().preview = None;
            return;
        };
        crate::profile_scope!("Navigation mesh preview");
        let colliders = NavigationContext::colliders(self);
        let Some(input) = BuildInput::new(self, object, &colliders) else {
            return;
        };
        let mut preview = self
            .navigation_mut()
            .preview
            .take()
            .filter(|preview| preview.object == object.entity());
        if let Some(preview) = &mut preview {
            preview.receive(self, object, wait);
        }
        let is_current = preview
            .as_ref()
            .is_some_and(|preview| preview.build.is_some() || preview.input == input);
        if !is_current {
            let (mesh, has_failed) =
                preview.map_or((None, false), |preview| (preview.mesh, preview.has_failed));
            let mut next = Preview {
                object: object.entity(),
                build: Some(std::thread::spawn({
                    let input = input.clone();
                    move || input.generate()
                })),
                input,
                mesh,
                has_failed,
            };
            if wait {
                next.receive(self, object, wait);
            }
            preview = Some(next);
        }
        self.navigation_mut().preview = preview;
    }
}

impl Preview {
    /// Takes the generated mesh if it is there, or once it is with `wait`.
    fn receive(&mut self, scene: &Scene, object: GameObject, wait: bool) {
        let Some(build) = self.build.take_if(|build| wait || build.is_finished()) else {
            return;
        };
        let mesh = match build.join() {
            Ok(Ok(mesh)) => Some(Arc::new(mesh)),
            Ok(Err(error)) => {
                // Dragging a setting must not fill the log.
                if !self.has_failed {
                    log_failure(scene, object, &error);
                }
                None
            }
            // The thread reported its panic itself.
            Err(_) => None,
        };
        self.has_failed = mesh.is_none();
        self.mesh = mesh;
    }
}

impl NavigationContext {
    /// Generates the mesh of each surface that has none yet, and drops the
    /// meshes of removed surfaces. Does nothing before the scene starts.
    pub(crate) fn prepare(scene: &mut Scene) {
        if !scene.started {
            return;
        }
        let surfaces: Vec<_> = scene.objects_with::<ComponentNavMeshSurface>().collect();
        let meshes = &mut scene.navigation_mut().meshes;
        meshes.retain(|entity, _| surfaces.iter().any(|surface| surface.entity() == *entity));
        let missing: Vec<_> = surfaces
            .into_iter()
            .filter(|surface| !meshes.contains_key(&surface.entity()))
            .collect();
        if missing.is_empty() {
            return;
        }
        crate::profile_scope!("Navigation meshes");
        let colliders = Self::colliders(scene);
        for object in missing {
            let Some(input) = BuildInput::new(scene, object, &colliders) else {
                continue;
            };
            let mesh = input
                .generate()
                .inspect_err(|error| log_failure(scene, object, error))
                .ok()
                .map(Arc::new);
            scene.navigation_mut().meshes.insert(object.entity(), mesh);
        }
    }

    fn colliders(scene: &mut Scene) -> Vec<StillCollider> {
        let mut shapes = std::mem::take(&mut scene.navigation_mut().shapes);
        let colliders = StillCollider::collect(scene, &mut shapes);
        scene.navigation_mut().shapes = shapes;
        colliders
    }
}

fn log_failure(scene: &Scene, object: GameObject, error: &GenerateError) {
    log::error!(
        "No navigation mesh for the surface {} ({}): {error}",
        scene.name(object),
        scene.uuid(object)
    );
}
