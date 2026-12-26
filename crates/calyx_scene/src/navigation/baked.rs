//! Meshes that packaging generated ahead of time, stored beside their scene in
//! the `.cxassets` file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use uuid::Uuid;

use crate::navigation::context::is_dynamic;
use crate::navigation::{ComponentNavMeshSurface, NavMesh};
use crate::scene::Scene;

/// The baked meshes of a scene's static surfaces, by the surface object's id.
pub(crate) type BakedMeshes = HashMap<Uuid, Arc<NavMesh>>;

/// Where the mesh of the surface on the object `surface` is, as a file below
/// the scene file `scene`. A scene file has nothing else below it.
pub(crate) fn baked_path(scene: &Path, surface: Uuid) -> PathBuf {
    scene.join(format!("{surface}.navmesh"))
}

impl Scene {
    /// Takes the baked meshes of the scene file `path`, which this scene was
    /// loaded from. Only a packaged game has any.
    pub(crate) fn read_baked_nav_meshes(&mut self, path: &Path) {
        let registries = self.registries().clone();
        let source = registries.assets().source();
        if !source.is_read_only(path) {
            return;
        }
        let surfaces: Vec<_> = self
            .objects_with::<ComponentNavMeshSurface>()
            .filter(|&object| !is_dynamic(self, object))
            .map(|object| self.uuid(object))
            .collect();
        for surface in surfaces {
            let Some(file) = source.resolve(&baked_path(path, surface)) else {
                continue;
            };
            let mesh = source
                .read(&file)
                .map_err(|err| err.to_string())
                .and_then(|bytes| NavMesh::from_bytes(&bytes).map_err(|err| err.to_string()));
            match mesh {
                Ok(mesh) => {
                    let baked = &mut self.navigation_mut().baked;
                    baked.insert(surface, Arc::new(mesh));
                }
                Err(err) => log::error!(
                    "Failed to load the navigation mesh {}: {err}",
                    file.display()
                ),
            }
        }
    }
}
