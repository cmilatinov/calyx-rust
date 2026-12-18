use super::*;
use crate::assets::material::Material;
use crate::assets::mesh::Mesh;
use crate::assets::texture::Texture;
use crate::scene::{Prefab, Scene};
use crate::utils::TypeUuid;

#[test]
fn asset_type_constants_match_their_types() {
    let pairs = [
        (TYPE_MESH, Mesh::type_uuid()),
        (TYPE_TEXTURE, Texture::type_uuid()),
        (TYPE_MATERIAL, Material::type_uuid()),
        (TYPE_PREFAB, Prefab::type_uuid()),
        (TYPE_SCENE, Scene::type_uuid()),
    ];
    for (constant, uuid) in pairs {
        assert_eq!(constant, uuid.to_string());
    }
}
