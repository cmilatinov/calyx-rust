//! Rapier shapes built from mesh assets, for the convex hull and triangle
//! mesh colliders.

use std::collections::HashMap;

use nalgebra::Point3;
use nalgebra_glm::Vec3;
use rapier3d::parry::transformation::try_convex_hull;
use rapier3d::prelude::SharedShape;

use crate::assets::mesh::Mesh;
use crate::assets::ResolvedRefs;
use crate::assets::{AssetHandle, AssetId, AssetRef};
use crate::registries::Registries;
use crate::render::mesh_cache::GeometrySignature;

/// Which shape a collider makes of its mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum MeshShapeKind {
    ConvexHull,
    TriangleMesh,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ShapeKey {
    kind: MeshShapeKind,
    mesh: AssetId,
    /// The bits of each scale factor, which hash and compare where floats
    /// do not.
    scale: [u32; 3],
}

struct CachedShape {
    /// The mesh the shape was built from. Holding it keeps its geometry's
    /// address, which `geometry` compares, from being reused.
    mesh: AssetHandle<Mesh>,
    geometry: GeometrySignature,
    /// `None` when the mesh makes no such shape, so the failure is logged
    /// once and not retried until the mesh changes.
    shape: Option<SharedShape>,
    used: bool,
}

/// The shapes a scene's mesh colliders use, by mesh and scale. Colliders of
/// the same mesh at the same scale share one shape. A shape is built again
/// when its mesh reloads, and dropped once a pass leaves it unused.
#[derive(Default)]
pub(super) struct MeshShapes {
    refs: ResolvedRefs,
    shapes: HashMap<ShapeKey, CachedShape>,
}

impl MeshShapes {
    /// Starts a pass over the scene's colliders.
    pub fn begin(&mut self, registries: &Registries) {
        self.refs.begin(registries);
        for shape in self.shapes.values_mut() {
            shape.used = false;
        }
    }

    /// The shape of `mesh` with `scale` applied to its vertices, the same
    /// [`SharedShape`] until the mesh reloads. `None` when the mesh does not
    /// load or makes no such shape.
    pub fn get(
        &mut self,
        registries: &Registries,
        kind: MeshShapeKind,
        mesh: &AssetRef<Mesh>,
        scale: Vec3,
    ) -> Option<SharedShape> {
        let mesh = self.refs.resolve(registries, mesh)?;
        let key = ShapeKey {
            kind,
            mesh: mesh.id(),
            scale: [scale.x.to_bits(), scale.y.to_bits(), scale.z.to_bits()],
        };
        let geometry = GeometrySignature::of(&mesh.read());
        if let Some(cached) = self.shapes.get_mut(&key) {
            if cached.mesh.ptr_id() == mesh.ptr_id() && cached.geometry == geometry {
                cached.used = true;
                return cached.shape.clone();
            }
        }
        let shape = build(kind, &mesh.read(), scale)
            .inspect_err(|err| {
                log::warn!(
                    "Mesh {} makes no {kind:?} collider: {err}",
                    registries.assets().asset_name(mesh.id())
                );
            })
            .ok();
        self.shapes.insert(
            key,
            CachedShape {
                mesh,
                geometry,
                shape: shape.clone(),
                used: true,
            },
        );
        shape
    }

    /// Ends a pass, dropping every shape it did not use.
    pub fn end(&mut self) {
        self.refs.end();
        self.shapes.retain(|_, shape| shape.used);
    }

    /// How many shapes the cache holds.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.shapes.len()
    }
}

/// Builds the shape of `mesh`'s vertices scaled by `scale`.
fn build(kind: MeshShapeKind, mesh: &Mesh, scale: Vec3) -> Result<SharedShape, String> {
    let points: Vec<_> = mesh
        .vertices
        .iter()
        .map(|vertex| Point3::from(vertex.component_mul(&scale)))
        .collect();
    match kind {
        // `SharedShape::convex_hull` panics on the points this refuses.
        MeshShapeKind::ConvexHull => {
            let (points, triangles) = try_convex_hull(&points).map_err(|err| err.to_string())?;
            SharedShape::convex_mesh(points, &triangles)
                .ok_or_else(|| "its vertices enclose no volume".to_owned())
        }
        MeshShapeKind::TriangleMesh => {
            let triangles = mesh
                .indices
                .chunks_exact(3)
                .map(|triangle| [triangle[0], triangle[1], triangle[2]])
                .collect();
            SharedShape::trimesh(points, triangles).map_err(|err| err.to_string())
        }
    }
}

#[cfg(test)]
mod tests;
