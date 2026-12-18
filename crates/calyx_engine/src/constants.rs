//! Engine values that tools outside the engine write into asset files.
//!
//! An asset's `.meta` names its type by UUID. The asset types declare theirs
//! with `#[uuid = "..."]`, which takes only a literal, so the same UUIDs are
//! repeated here as constants for the authoring tools, and a test holds each
//! constant to its type's `TypeUuid`.

/// The type UUID of [`Mesh`](crate::assets::mesh::Mesh).
pub const TYPE_MESH: &str = "792d264b-de6f-4431-b59f-76f18fdb3bfe";
/// The type UUID of [`Texture`](crate::assets::texture::Texture).
pub const TYPE_TEXTURE: &str = "8ba4ccec-85ab-45f5-b4ee-2e803ef548a2";
/// The type UUID of [`Material`](crate::assets::material::Material).
pub const TYPE_MATERIAL: &str = "f98a7f41-84d4-482d-b7af-a670b07035ae";
/// The type UUID of [`Prefab`](crate::scene::Prefab).
pub const TYPE_PREFAB: &str = "960f1d60-3ad4-4f1d-92d3-cceb0e0623d7";
/// The type UUID of [`Scene`](crate::scene::Scene).
pub const TYPE_SCENE: &str = "9946a2e7-e022-447e-8e60-528da548087f";

#[cfg(test)]
mod tests;
