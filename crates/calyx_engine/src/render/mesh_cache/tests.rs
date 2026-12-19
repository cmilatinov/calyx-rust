use super::*;
use crate::test_support::test_render_context;
use nalgebra_glm::vec3;

fn triangle(offset: f32) -> Mesh {
    Mesh {
        vertices: vec![
            vec3(offset, 0.0, 0.0),
            vec3(offset + 1.0, 0.0, 0.0),
            vec3(offset, 1.0, 0.0),
        ],
        indices: vec![0, 1, 2],
        ..Mesh::new()
    }
}

fn buffers(cache: &MeshCache, id: AssetId) -> wgpu::Buffer {
    cache
        .get(id)
        .expect("the mesh is cached")
        .vertex_buffer
        .clone()
}

#[test]
fn an_asset_mesh_is_built_once_and_again_when_its_geometry_is_replaced() {
    let render_context = test_render_context();
    let device = render_context.device();
    let mesh = AssetHandle::new(triangle(0.0));
    let mut cache = MeshCache::default();

    cache.begin_frame();
    cache.add_asset(device, &mesh);
    cache.end_frame();
    let first = buffers(&cache, mesh.id());
    assert_eq!(cache.get(mesh.id()).unwrap().vertex_count(), 3);
    assert_eq!(cache.get(mesh.id()).unwrap().index_count(), 3);

    cache.begin_frame();
    cache.add_asset(device, &mesh);
    cache.end_frame();
    assert_eq!(buffers(&cache, mesh.id()), first, "same geometry");

    // A reload writes a new mesh into the same handle.
    let mut reloaded = triangle(2.0);
    reloaded.vertices.push(vec3(3.0, 3.0, 0.0));
    *mesh.write() = reloaded;
    cache.begin_frame();
    cache.add_asset(device, &mesh);
    cache.end_frame();
    assert_ne!(buffers(&cache, mesh.id()), first, "reloaded geometry");
    assert_eq!(cache.get(mesh.id()).unwrap().vertex_count(), 4);
}

#[test]
fn a_mesh_not_drawn_in_a_frame_is_dropped() {
    let render_context = test_render_context();
    let device = render_context.device();
    let asset = AssetHandle::new(triangle(0.0));
    let built = BuiltMesh::new(device, &triangle(1.0));
    let mut cache = MeshCache::default();

    cache.begin_frame();
    cache.add_asset(device, &asset);
    cache.add_built(&built);
    cache.end_frame();
    assert!(cache.get(asset.id()).is_some());
    assert_eq!(buffers(&cache, built.id), built.gpu.vertex_buffer);

    cache.begin_frame();
    cache.add_built(&built);
    cache.end_frame();
    assert!(cache.get(asset.id()).is_none());
    assert!(cache.get(built.id).is_some());

    cache.begin_frame();
    cache.end_frame();
    assert!(cache.get(built.id).is_none());
}
