use super::ViewInstances;
use crate::assets::mesh::{BoneTransform, Instance, Mesh};
use crate::assets::AssetId;
use crate::test_support::test_render_context;

#[test]
fn instance_bind_group_is_reused_until_a_buffer_is_reallocated() {
    let render_context = test_render_context();
    let (device, queue) = (render_context.device(), render_context.queue());
    let mesh = AssetId::new_v4();
    let mut view = ViewInstances::new(device);
    view.push(mesh, Instance::default());
    view.upload(device, queue, mesh, 0, &[]);
    let first = view
        .bind_group(mesh)
        .cloned()
        .expect("the mesh has an instance bind group");

    view.upload(device, queue, mesh, 0, &[]);
    assert_eq!(view.bind_group(mesh), Some(&first), "unchanged buffers");

    for _ in 0..1000 {
        view.push(mesh, Instance::default());
    }
    view.upload(device, queue, mesh, 0, &[]);
    let grown = view
        .bind_group(mesh)
        .cloned()
        .expect("the grown buffer has a bind group");
    assert_ne!(grown, first, "a grown instance buffer rebuilds the group");

    view.begin_frame();
    view.push(mesh, Instance::default());
    view.upload(device, queue, mesh, 0, &[]);
    assert_eq!(
        view.bind_group(mesh),
        Some(&grown),
        "fewer instances fit the buffer as it is"
    );

    let bones = vec![BoneTransform::default(); Mesh::MAX_BONES];
    view.upload(device, queue, mesh, 1, &bones);
    assert_ne!(
        view.bind_group(mesh),
        Some(&grown),
        "a reallocated bone buffer rebuilds the group"
    );
}

#[test]
fn a_mesh_drawn_in_no_frame_is_dropped() {
    let render_context = test_render_context();
    let (device, queue) = (render_context.device(), render_context.queue());
    let mesh = AssetId::new_v4();
    let mut view = ViewInstances::new(device);
    view.push(mesh, Instance::default());
    view.upload(device, queue, mesh, 0, &[]);

    view.begin_frame();
    assert_eq!(view.count(mesh), 0, "a new frame batches its own instances");
    assert!(
        view.bind_group(mesh).is_some(),
        "kept while drawn last frame"
    );

    view.begin_frame();
    assert!(
        view.bind_group(mesh).is_none(),
        "dropped after a frame that drew none of it"
    );
}
