use super::*;
use crate::assets::material::{MaterialTexture, ShaderVariableValue};
use crate::render::mesh_cache::MeshCache;
use crate::render::{AssetRenderState, Shader};
use crate::test_support::TestAssets;
use uuid::Uuid;

mod hot_reload;

/// The bind groups `cache` prepares for `materials` this frame, by material.
fn prepare(
    cache: &mut MaterialCache,
    context: &Registries,
    materials: &[&AssetHandle<Material>],
    default_texture: &AssetHandle<Texture>,
) -> MaterialBindGroups {
    let mut state = AssetRenderState::default();
    for material in materials {
        state.materials.insert(material.id(), (*material).clone());
        let shader = material.read().shader.get_ref(context);
        let shader = shader.expect("the material's shader is loaded");
        state.shaders.insert(shader.id(), shader);
        material
            .read()
            .collect_textures(context, &mut state.textures, default_texture.clone());
    }
    let meshes = MeshCache::default();
    let locked = state.lock(&meshes);
    let render_context = context.render_context();
    cache.prepare(
        render_context.device(),
        render_context.queue(),
        context,
        default_texture.clone(),
        &locked,
    )
}

fn pbr_material(context: &Registries) -> AssetHandle<Material> {
    let shader = context
        .assets()
        .load::<Shader>("engine/shaders/mesh/pbr")
        .expect("missing pbr shader");
    AssetHandle::from_id_value(Uuid::new_v4(), Material::from_shader(context, shader))
}

#[test]
fn drops_the_materials_a_frame_does_not_draw() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let default_texture = context.assets().white_texture().expect("the white texture");
    let kept = pbr_material(&context);
    let dropped = pbr_material(&context);
    let mut cache = MaterialCache::default();

    prepare(&mut cache, &context, &[&kept, &dropped], &default_texture);
    assert!(cache.contains(kept.id()) && cache.contains(dropped.id()));
    prepare(&mut cache, &context, &[&kept], &default_texture);

    assert!(cache.contains(kept.id()));
    assert!(!cache.contains(dropped.id()));
}

#[test]
fn a_bind_group_is_rebuilt_only_when_what_it_binds_changes() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let default_texture = context.assets().white_texture().expect("the white texture");
    let material = pbr_material(&context);
    let mut cache = MaterialCache::default();
    let groups = |cache: &mut MaterialCache| {
        prepare(cache, &context, &[&material], &default_texture)
            .remove(&material.id())
            .expect("the material has bind groups")
    };

    let first = groups(&mut cache);
    assert!(first.contains_key(&3), "the pbr material binds group 3");
    assert!(material
        .write()
        .set_variable("roughness", ShaderVariableValue::Float(0.25)));
    assert_eq!(
        groups(&mut cache),
        first,
        "a changed value is written into the same buffer"
    );

    assert!(material.write().set_variable(
        "base_color_texture",
        ShaderVariableValue::Texture2D(MaterialTexture::Color([0.0, 0.0, 0.0, 1.0])),
    ));
    assert_ne!(
        groups(&mut cache).get(&3),
        first.get(&3),
        "a changed texture builds the group again"
    );
}
