use std::collections::HashMap;
use std::sync::Arc;
use std::thread::JoinHandle;

use legion::Entity;
use uuid::Uuid;

use crate::navigation::build::{BuildInput, StillCollider};
use crate::navigation::{ComponentNavMeshSurface, GenerateError, NavMesh};
use crate::physics::MeshShapes;
use crate::scene::{GameObject, Scene};

/// The least time between the starts of two builds of a dynamic surface, in
/// seconds of game time.
const REBUILD_INTERVAL: f32 = 0.25;

/// A scene's navigation meshes.
#[derive(Default)]
pub(crate) struct NavigationContext {
    /// The mesh of each surface in a started scene.
    surfaces: HashMap<Entity, SurfaceMesh>,
    /// The mesh of the surface selected in the editor, in a scene that has not
    /// started.
    preview: Option<(Entity, SurfaceMesh)>,
    shapes: MeshShapes,
}

/// A surface's mesh, which another thread can generate again.
#[derive(Default)]
struct SurfaceMesh {
    /// `None` until it is generated, and when it could not be.
    mesh: Option<Arc<NavMesh>>,
    /// What `mesh` is generated from, or will be once `build` is done. A
    /// static surface that has started keeps none.
    input: Option<BuildInput>,
    build: Option<JoinHandle<Result<NavMesh, GenerateError>>>,
    has_failed: bool,
    /// How long until a dynamic surface may start its next build.
    cooldown: f32,
}

impl Scene {
    /// The mesh of the navigation surface on `object`. `None` when the object
    /// has no surface, when its mesh could not be generated, and before the
    /// scene starts, except for the one [`Self::preview_nav_mesh`] made.
    pub fn nav_mesh(&self, object: GameObject) -> Option<Arc<NavMesh>> {
        let NavigationContext {
            surfaces, preview, ..
        } = self.navigation();
        let entity = object.entity();
        let preview = || {
            preview
                .as_ref()
                .filter(|(selected, _)| *selected == entity)
                .map(|(_, surface)| surface)
        };
        surfaces.get(&entity).or_else(preview)?.mesh.clone()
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
        let mut surface = self
            .navigation_mut()
            .preview
            .take()
            .filter(|(selected, _)| *selected == object.entity())
            .map(|(_, surface)| surface)
            .unwrap_or_default();
        surface.receive(self, object, wait);
        if surface.start(input) && wait {
            surface.receive(self, object, wait);
        }
        self.navigation_mut().preview = Some((object.entity(), surface));
    }
}

impl SurfaceMesh {
    /// Starts to generate the mesh for `input` on another thread, unless it is
    /// the one there already or another build is running.
    fn start(&mut self, input: BuildInput) -> bool {
        if self.build.is_some() || self.input.as_ref() == Some(&input) {
            return false;
        }
        self.build = Some(std::thread::spawn({
            let input = input.clone();
            move || input.generate()
        }));
        self.input = Some(input);
        true
    }

    /// Takes the generated mesh if it is there, or once it is with `wait`.
    fn receive(&mut self, scene: &Scene, object: GameObject, wait: bool) {
        let Some(build) = self.build.take_if(|build| wait || build.is_finished()) else {
            return;
        };
        // The thread reported its panic itself.
        self.set(scene, object, build.join().ok());
    }

    fn set(
        &mut self,
        scene: &Scene,
        object: GameObject,
        result: Option<Result<NavMesh, GenerateError>>,
    ) {
        // Dragging a setting must not fill the log.
        if let (Some(Err(error)), false) = (&result, self.has_failed) {
            log::error!(
                "No navigation mesh for the surface {} ({}): {error}",
                scene.name(object),
                scene.uuid(object)
            );
        }
        self.mesh = result.and_then(Result::ok).map(Arc::new);
        self.has_failed = self.mesh.is_none();
    }
}

impl NavigationContext {
    /// Generates the mesh of each surface that has none yet, and drops the
    /// meshes of removed surfaces. Does nothing before the scene starts.
    pub(crate) fn prepare(scene: &mut Scene) {
        if !scene.started {
            return;
        }
        let objects: Vec<_> = scene.objects_with::<ComponentNavMeshSurface>().collect();
        let surfaces = &mut scene.navigation_mut().surfaces;
        surfaces.retain(|entity, _| objects.iter().any(|object| object.entity() == *entity));
        let missing: Vec<_> = objects
            .into_iter()
            .filter(|object| !surfaces.contains_key(&object.entity()))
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
            let mut surface = SurfaceMesh::default();
            surface.set(scene, object, Some(input.generate()));
            surface.input = is_dynamic(scene, object).then_some(input);
            scene
                .navigation_mut()
                .surfaces
                .insert(object.entity(), surface);
        }
    }

    /// Generates the meshes of dynamic surfaces again, on other threads, when
    /// their colliders have changed. `seconds` is the game time since the last
    /// call. With `wait`, the new meshes are there when this returns.
    pub(crate) fn update(scene: &mut Scene, seconds: f32, wait: bool) {
        let objects: Vec<_> = scene
            .objects_with::<ComponentNavMeshSurface>()
            .filter(|&object| is_dynamic(scene, object))
            .collect();
        if objects.is_empty() {
            return;
        }
        crate::profile_scope!("Dynamic navigation meshes");
        // All of the frame's builds see the same colliders, and most frames
        // need them only to find that nothing changed.
        let mut colliders = None;
        for object in objects {
            let entity = object.entity();
            let Some(mut surface) = scene.navigation_mut().surfaces.remove(&entity) else {
                continue;
            };
            surface.receive(scene, object, wait);
            surface.cooldown = (surface.cooldown - seconds).max(0.0);
            if surface.build.is_none() && surface.cooldown <= 0.0 {
                let colliders = colliders.get_or_insert_with(|| Self::colliders(scene));
                let input = BuildInput::new(scene, object, colliders);
                if input.is_some_and(|input| surface.start(input)) {
                    surface.cooldown = REBUILD_INTERVAL;
                    if wait {
                        surface.receive(scene, object, wait);
                    }
                }
            }
            scene.navigation_mut().surfaces.insert(entity, surface);
        }
    }

    fn colliders(scene: &mut Scene) -> Vec<StillCollider> {
        let mut shapes = std::mem::take(&mut scene.navigation_mut().shapes);
        let colliders = StillCollider::collect(scene, &mut shapes);
        scene.navigation_mut().shapes = shapes;
        colliders
    }
}

fn is_dynamic(scene: &Scene, object: GameObject) -> bool {
    scene
        .read_component::<ComponentNavMeshSurface, _, _>(object, |surface| surface.dynamic)
        .unwrap_or(false)
}

#[cfg(test)]
mod tests;
