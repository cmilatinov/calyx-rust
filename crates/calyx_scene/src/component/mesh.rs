use crate as calyx_engine;
use crate::assets::material::Material;
use crate::assets::mesh::Mesh;
use crate::assets::AssetRef;
use crate::component::component;

/// Mesh renderer component for static geometry.
// The scene renderer skips a disabled mesh: it is neither drawn nor
// picked.
#[component(uuid = "93fd32b1-7127-4c88-8e89-893512af58de", can_disable)]
#[reflect_attr(name = "Mesh Renderer")]
#[serde(default)]
pub struct ComponentMesh {
    /// Mesh asset to draw.
    pub mesh: AssetRef<Mesh>,
    /// Material asset applied to the mesh.
    pub material: AssetRef<Material>,
    /// Whether the mesh draws into the shadow maps of shadowed lights.
    pub cast_shadows: bool,
    /// Whether the mesh shows only as the shadow it casts, as the body of the
    /// player a first-person camera looks out of does.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub shadow_only: bool,
}

impl Default for ComponentMesh {
    fn default() -> Self {
        Self {
            mesh: Default::default(),
            material: Default::default(),
            cast_shadows: true,
            shadow_only: false,
        }
    }
}
