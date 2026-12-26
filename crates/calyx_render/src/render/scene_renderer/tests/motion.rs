//! The motion vectors a pass reads as `SceneInput::Velocity`: the camera's,
//! the moved objects' and the moved bones', and no false motion where there
//! is nothing to compare with.

use super::*;
use crate::assets::mesh::BoneTransform;
use std::sync::atomic::{AtomicBool, Ordering};

const SIZE: (u32, u32) = (64, 64);
const CENTER: (u32, u32) = (32, 32);
/// The z of the front face of a unit cube at the origin, which
/// [`front_camera`] looks at.
const FRONT: f32 = -0.5;

/// An `Hdr` pass that reads the motion vectors while `reads` is set and
/// copies its input to its output.
struct VelocityReader {
    reads: Arc<AtomicBool>,
}

impl PostProcessPass for VelocityReader {
    fn name(&self) -> &str {
        "velocity_reader"
    }
    fn stage(&self) -> PostProcessStage {
        PostProcessStage::Hdr
    }
    fn inputs(&self) -> PassInputs {
        SceneInput::Velocity.into()
    }
    fn enabled(&self, _settings: &PostProcessSettings) -> bool {
        self.reads.load(Ordering::Relaxed)
    }
    fn prepare(&mut self, _context: &PassContext, _: &PostProcessSettings) {}
    fn record(
        &mut self,
        _context: &PassContext,
        encoder: &mut wgpu::CommandEncoder,
        io: PassIo,
    ) -> Result<(), NoPipeline> {
        let velocity = io.velocity.expect("the chain hands over the vectors");
        assert_eq!(velocity.descriptor.size, io.input.descriptor.size);
        assert_eq!(velocity.descriptor.sample_count, 1);
        encoder.copy_texture_to_texture(
            io.input.texture.as_image_copy(),
            io.output.texture.as_image_copy(),
            io.output.descriptor.size,
        );
        Ok(())
    }
}

/// A renderer whose chain reads the motion vectors while the flag is set, as
/// it starts.
fn reading_renderer(context: &Registries, samples: u32) -> (SceneRenderer, Arc<AtomicBool>) {
    let mut renderer = renderer(context, samples, SIZE);
    let reads = Arc::new(AtomicBool::new(true));
    renderer.post_process_mut().push(Box::new(VelocityReader {
        reads: reads.clone(),
    }));
    (renderer, reads)
}

fn draw(renderer: &mut SceneRenderer, (camera, transform): &(Camera, Transform), scene: &Scene) {
    renderer.render_scene_base(&SceneView::new(camera, transform), scene, None, None);
    renderer.finalize_scene();
}

/// The motion vector the last frame wrote at `pixel`.
fn vector_at(renderer: &SceneRenderer, context: &Registries, pixel: (u32, u32)) -> [f32; 2] {
    let target = renderer
        .motion_vectors
        .target()
        .expect("the frame wrote motion vectors");
    let bytes = read_texel(context.render_context(), target, pixel);
    [0, 2].map(|at| half_to_f32(u16::from_le_bytes([bytes[at], bytes[at + 1]])))
}

/// Pixels all over the frame: its corners, its middle and points between.
fn assert_still(renderer: &SceneRenderer, context: &Registries, what: &str) {
    for x in [0, 20, 32, 44, 63] {
        for y in [0, 20, 32, 44, 63] {
            assert_eq!(
                vector_at(renderer, context, (x, y)),
                [0.0, 0.0],
                "{what}, at ({x}, {y})"
            );
        }
    }
}

fn assert_vector(actual: [f32; 2], expected: [f32; 2], what: &str) {
    assert!(
        (0..2).all(|axis| (actual[axis] - expected[axis]).abs() < 2e-4),
        "{what}: expected {expected:?}, got {actual:?}"
    );
}

/// The UV `point` shows at through `camera`.
fn uv((camera, transform): &(Camera, Transform), point: Vec3) -> [f32; 2] {
    let clip =
        camera.projection * transform.inverse_matrix() * vec4(point.x, point.y, point.z, 1.0);
    [clip.x / clip.w * 0.5 + 0.5, 0.5 - clip.y / clip.w * 0.5]
}

/// The point of the plane at `z` in the middle of `pixel`.
fn seen_at((camera, transform): &(Camera, Transform), pixel: (u32, u32), z: f32) -> Vec3 {
    let ray = camera
        .screen_ray(
            transform,
            glm::vec2(pixel.0 as f32 + 0.5, pixel.1 as f32 + 0.5),
            glm::vec2(SIZE.0 as f32, SIZE.1 as f32),
        )
        .expect("the camera sees the pixel");
    ray.origin + ray.direction * ((z - ray.origin.z) / ray.direction.z)
}

/// The vector of a surface now at `point` before `now`, and before that at
/// `previous` before `last`.
fn expected(
    now: &(Camera, Transform),
    point: Vec3,
    last: &(Camera, Transform),
    previous: Vec3,
) -> [f32; 2] {
    let (now, last) = (uv(now, point), uv(last, previous));
    [now[0] - last[0], now[1] - last[1]]
}

/// [`front_camera`] 5 units away, moved by `offset` and turned by `yaw`.
fn camera_at(offset: Vec3, yaw: f32) -> (Camera, Transform) {
    let (camera, transform) = front_camera(1.0, 5.0);
    let transform = Transform::from_components(
        transform.position + offset,
        UnitQuaternion::face_towards(&vec3(yaw.sin(), 0.0, yaw.cos()), &vec3(0.0, 1.0, 0.0)),
        vec3(1.0, 1.0, 1.0),
    );
    (camera, transform)
}

fn cube_scene(context: &Registries, name: &str) -> (SceneBuilder, Uuid) {
    let cube = context.assets().cube().expect("missing cube mesh");
    let material = pbr_material(context, name);
    let mut builder = SceneBuilder::new(context.clone());
    let uuid = spawn_mesh(&mut builder, "cube", &cube, &material, Vec3::zeros());
    (builder, uuid)
}

fn place(scene: &mut Scene, uuid: Uuid, position: Vec3) {
    let object = scene.find(uuid).expect("the object exists");
    scene.set_transform(object, &glm::translation(&position));
}

/// The sample counts the test adapter renders at.
fn sample_counts(context: &Registries) -> impl Iterator<Item = u32> + '_ {
    [1, 4]
        .into_iter()
        .filter(|samples| renders_at(context.render_context(), *samples))
}

#[test]
fn a_still_scene_has_no_motion() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let (builder, _) = cube_scene(&context, "test/motion_still");
    let scene = builder.finish();
    let camera = camera_at(vec3(0.3, 0.2, 0.0), 0.1);
    for samples in sample_counts(&context) {
        let (mut renderer, _) = reading_renderer(&context, samples);
        draw(&mut renderer, &camera, &scene);
        assert_still(&renderer, &context, "the first frame");
        draw(&mut renderer, &camera, &scene);
        assert_still(&renderer, &context, "the second frame");
    }
}

#[test]
fn a_moved_camera_moves_the_scene_by_its_depth_and_the_sky_only_by_turning() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let (builder, _) = cube_scene(&context, "test/motion_camera");
    let scene = builder.finish();
    let start = camera_at(Vec3::zeros(), 0.0);
    for samples in sample_counts(&context) {
        let (mut renderer, _) = reading_renderer(&context, samples);
        draw(&mut renderer, &start, &scene);

        let moved = camera_at(vec3(0.2, -0.1, 0.5), 0.0);
        draw(&mut renderer, &moved, &scene);
        let point = seen_at(&moved, CENTER, FRONT);
        let vector = vector_at(&renderer, &context, CENTER);
        assert_vector(
            vector,
            expected(&moved, point, &start, point),
            &format!("the cube from a moved camera at {samples} samples"),
        );
        assert!(
            vector[0] < 0.0 && vector[1] < 0.0,
            "a camera moving right and down moves the cube left and up: {vector:?}"
        );
        assert_vector(
            vector_at(&renderer, &context, (2, 2)),
            [0.0, 0.0],
            "the sky is too far away to shift",
        );

        let turned = camera_at(vec3(0.2, -0.1, 0.5), 0.1);
        draw(&mut renderer, &turned, &scene);
        let point = seen_at(&turned, CENTER, FRONT);
        assert_vector(
            vector_at(&renderer, &context, CENTER),
            expected(&turned, point, &moved, point),
            "the cube from a turned camera",
        );
        // The camera only turned, so any point along the pixel's ray does.
        let sky = seen_at(&turned, (2, 2), 50.0);
        let vector = vector_at(&renderer, &context, (2, 2));
        assert_vector(
            vector,
            expected(&turned, sky, &moved, sky),
            "the sky from a turned camera",
        );
        assert!(vector[0] < -0.05, "the sky turns to the left: {vector:?}");

        draw(&mut renderer, &turned, &scene);
        assert_still(&renderer, &context, "the camera stopped");
    }
}

#[test]
fn a_surface_that_was_behind_the_last_camera_came_from_off_the_screen() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let (builder, _) = cube_scene(&context, "test/motion_behind");
    let scene = builder.finish();
    let (mut renderer, _) = reading_renderer(&context, 1);
    let past_the_cube = camera_at(vec3(0.3, 0.3, 10.0), 0.0);
    draw(&mut renderer, &past_the_cube, &scene);
    draw(&mut renderer, &camera_at(Vec3::zeros(), 0.0), &scene);
    let vector = vector_at(&renderer, &context, CENTER);
    assert!(
        vector.iter().any(|axis| axis.abs() > 1.0),
        "the cube's previous position is off the screen: {vector:?}"
    );
}

#[test]
fn a_moved_object_moves_only_where_it_shows() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let cube = context.assets().cube().expect("missing cube mesh");
    let camera = camera_at(Vec3::zeros(), 0.0);
    for samples in sample_counts(&context) {
        for batched in [true, false] {
            let what = format!("batched at first: {batched}, {samples} samples");
            let (mut builder, uuid) = cube_scene(&context, "test/motion_object");
            if !batched {
                keep_unbatched(&mut builder, uuid);
            }
            // A small still cube in front of the moving one's middle.
            let still = pbr_material(&context, "test/motion_occluder");
            spawn_box(
                &mut builder,
                "occluder",
                &cube,
                &still,
                vec3(0.0, 0.0, -1.5),
                Vec3::repeat(0.2),
            );
            let mut scene = builder.finish();
            let (mut renderer, _) = reading_renderer(&context, samples);
            draw(&mut renderer, &camera, &scene);

            let mut last = Vec3::zeros();
            for now in [vec3(0.1, 0.05, 0.0), vec3(0.15, 0.05, 0.0)] {
                place(&mut scene, uuid, now);
                draw(&mut renderer, &camera, &scene);
                let pixel = project(&camera.0, &camera.1, vec3(0.4, 0.3, FRONT), SIZE);
                let point = seen_at(&camera, pixel, FRONT);
                let vector = vector_at(&renderer, &context, pixel);
                assert_vector(
                    vector,
                    expected(&camera, point, &camera, point - (now - last)),
                    &what,
                );
                assert!(vector[0] > 0.0, "it moves right, {what}: {vector:?}");
                assert_eq!(
                    vector_at(&renderer, &context, CENTER),
                    [0.0, 0.0],
                    "the occluder hides the moving cube, {what}"
                );
                assert_eq!(vector_at(&renderer, &context, (2, 2)), [0.0, 0.0], "{what}");
                last = now;
            }

            draw(&mut renderer, &camera, &scene);
            assert_still(&renderer, &context, &format!("the cube stopped, {what}"));
        }
    }
}

#[test]
fn a_moved_mesh_drawn_forward_has_its_motion() {
    let assets = unlit_assets();
    let context = assets.registries();
    let cube = context.assets().cube().expect("missing cube mesh");
    let material = unlit_material(&context, "test/motion_unlit", [1.0, 0.0, 0.0, 1.0]);
    let mut builder = SceneBuilder::new(context.clone());
    let uuid = spawn_mesh(&mut builder, "cube", &cube, &material, Vec3::zeros());
    let mut scene = builder.finish();
    let camera = camera_at(Vec3::zeros(), 0.0);
    let (mut renderer, _) = reading_renderer(&context, 1);
    draw(&mut renderer, &camera, &scene);
    let step = vec3(0.1, 0.0, 0.0);
    place(&mut scene, uuid, step);
    draw(&mut renderer, &camera, &scene);
    let point = seen_at(&camera, CENTER, FRONT);
    assert_vector(
        vector_at(&renderer, &context, CENTER),
        expected(&camera, point, &camera, point - step),
        "the unlit cube",
    );
}

#[test]
fn a_moved_bone_moves_its_skin() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let mesh = skinned_cube(&context, "test/motion_skin", "hip", Mat4::identity());
    let material = pbr_material(&context, "test/motion_skinned");
    let camera = camera_at(Vec3::zeros(), 0.0);
    let palette = |offset: Vec3| {
        vec![BoneTransform {
            transform: glm::translation(&offset).into(),
        }]
    };
    for samples in sample_counts(&context) {
        let mut builder = SceneBuilder::new(context.clone());
        // Another instance first, so the moving one's palette is not at 0.
        let [_, moving] = [-3.0, 0.0].map(|x| {
            let (_, _, skinned) = spawn_skinned_model(
                &mut builder,
                &mesh,
                &material,
                glm::translation(&vec3(x, 0.0, 0.0)),
                Mat4::identity(),
                palette(Vec3::zeros()),
            );
            skinned
        });
        let mut scene = builder.finish();
        let (mut renderer, _) = reading_renderer(&context, samples);
        draw(&mut renderer, &camera, &scene);

        let step = vec3(0.1, -0.05, 0.0);
        scene
            .write_component(moving, |skin: &mut ComponentSkinnedMesh| {
                skin.bone_transforms = palette(step);
            })
            .expect("the model has a skinned mesh");
        draw(&mut renderer, &camera, &scene);
        let point = seen_at(&camera, CENTER, FRONT);
        assert_vector(
            vector_at(&renderer, &context, CENTER),
            expected(&camera, point, &camera, point - step),
            &format!("the posed cube at {samples} samples"),
        );

        draw(&mut renderer, &camera, &scene);
        assert_still(&renderer, &context, "the bone stopped");
    }
}

#[test]
fn nothing_moves_when_there_is_no_last_frame_to_compare_with() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let (builder, uuid) = cube_scene(&context, "test/motion_reset");
    let mut scene = builder.finish();
    let start = camera_at(Vec3::zeros(), 0.0);
    let moved = camera_at(vec3(0.3, 0.0, 0.0), 0.1);
    let (mut renderer, reads) = reading_renderer(&context, 1);
    draw(&mut renderer, &start, &scene);

    // The camera moves in each of these frames, and would show.
    let (other, _) = cube_scene(&context, "test/motion_other");
    draw(&mut renderer, &moved, &other.finish());
    assert_still(&renderer, &context, "another scene");

    draw(&mut renderer, &start, &scene);
    renderer.resize_textures(80, 72);
    draw(&mut renderer, &moved, &scene);
    assert_still(&renderer, &context, "another size");

    reads.store(false, Ordering::Relaxed);
    draw(&mut renderer, &moved, &scene);
    reads.store(true, Ordering::Relaxed);
    draw(&mut renderer, &start, &scene);
    assert_still(&renderer, &context, "the first frame that reads them again");

    // A hidden object comes back somewhere else.
    let object = scene.find(uuid).expect("the cube exists");
    place(&mut scene, uuid, vec3(0.05, 0.0, 0.0));
    draw(&mut renderer, &start, &scene);
    scene.set_component_enabled::<ComponentMesh>(object, false);
    draw(&mut renderer, &start, &scene);
    scene.set_component_enabled::<ComponentMesh>(object, true);
    place(&mut scene, uuid, vec3(0.2, 0.1, 0.0));
    draw(&mut renderer, &start, &scene);
    assert_still(&renderer, &context, "an object's first frame");
}

#[test]
fn two_views_compare_each_with_its_own_last_frame() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let (builder, _) = cube_scene(&context, "test/motion_views");
    let scene = builder.finish();
    let mut draws = DrawCollection::new(&context).expect("the white texture loads");
    let (mut first, _) = reading_renderer(&context, 1);
    let (mut second, _) = reading_renderer(&context, 1);
    let still = camera_at(Vec3::zeros(), 0.0);
    let path = [
        camera_at(vec3(0.5, 0.0, 0.0), 0.0),
        camera_at(vec3(0.7, 0.0, 0.0), 0.0),
    ];
    for moving in &path {
        draws.collect(&scene);
        for (renderer, (camera, transform)) in [(&mut first, &still), (&mut second, moving)] {
            renderer.render_scene_with(
                &draws,
                &SceneView::new(camera, transform),
                &scene,
                None,
                None,
            );
            renderer.finalize_scene();
        }
    }
    assert_still(&first, &context, "the still view");
    let pixel = project(&path[1].0, &path[1].1, vec3(0.0, 0.0, FRONT), SIZE);
    let point = seen_at(&path[1], pixel, FRONT);
    assert_vector(
        vector_at(&second, &context, pixel),
        expected(&path[1], point, &path[0], point),
        "the moving view",
    );
}

#[test]
fn a_chain_that_does_not_read_the_vectors_keeps_none_and_shows_the_same_image() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let (mut builder, uuid) = cube_scene(&context, "test/motion_unread");
    spawn_sun(&mut builder, vec3(0.3, -1.0, 0.5));
    let mut scene = builder.finish();
    let camera = camera_at(vec3(0.3, 0.5, 0.0), 0.0);
    let (mut reading, reads) = reading_renderer(&context, 1);
    let mut plain = renderer(&context, 1, SIZE);
    for step in 0..3 {
        place(&mut scene, uuid, vec3(0.1 * step as f32, 0.0, 0.0));
        draw(&mut reading, &camera, &scene);
        draw(&mut plain, &camera, &scene);
        assert!(reading.motion_vectors.target().is_some());
        assert!(plain.motion_vectors.target().is_none());
        assert_eq!(
            read_scene_texture(&reading, context.render_context()),
            read_scene_texture(&plain, context.render_context()),
            "writing the vectors changes no pixel of the image"
        );
    }
    reads.store(false, Ordering::Relaxed);
    draw(&mut reading, &camera, &scene);
    assert!(
        reading.motion_vectors.target().is_none(),
        "the vectors are freed once nothing reads them"
    );
}

/// The far object comes first in the scene and draws after the near one, being on another level.
#[test]
fn moved_objects_on_different_levels_of_one_mesh_keep_their_own_vectors() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let cube = context.assets().cube().expect("missing cube mesh");
    let scaled = |scale: f32| {
        let cube = cube.read();
        Mesh {
            vertices: cube.vertices.iter().map(|vertex| vertex * scale).collect(),
            normals: cube.normals.clone(),
            indices: cube.indices.clone(),
            ..Mesh::new()
        }
    };
    let mut mesh = scaled(1.0);
    mesh.lods = Some(crate::assets::mesh::MeshLods {
        levels: vec![scaled(4.0)],
        center: Vec3::zeros(),
        radius: 0.8,
    });
    let mesh = context
        .assets()
        .create_or_update("test/motion_lods".into(), mesh)
        .unwrap();
    let material = pbr_material(&context, "test/motion_lods_material");
    let (far, near) = (vec3(6.0, 0.0, 20.0), vec3(-0.5, 0.0, 0.0));
    let mut builder = SceneBuilder::new(context.clone());
    let [far_uuid, near_uuid] = [("far", far), ("near", near)]
        .map(|(name, position)| spawn_mesh(&mut builder, name, &mesh, &material, position));
    let mut scene = builder.finish();
    let camera = camera_at(Vec3::zeros(), 0.0);
    let (mut renderer, _) = reading_renderer(&context, 1);
    draw(&mut renderer, &camera, &scene);

    let (far_moved, near_moved) = (vec3(0.5, 0.25, 0.0), vec3(-0.1, 0.05, 0.0));
    place(&mut scene, far_uuid, far + far_moved);
    place(&mut scene, near_uuid, near + near_moved);
    draw(&mut renderer, &camera, &scene);

    // The front faces of the simple level's larger cube and of the detailed one.
    for (center, moved, front) in [
        (far + far_moved, far_moved, 18.0),
        (near + near_moved, near_moved, FRONT),
    ] {
        let face = vec3(center.x, center.y, front);
        let pixel = project(&camera.0, &camera.1, face, SIZE);
        let point = seen_at(&camera, pixel, front);
        assert_vector(
            vector_at(&renderer, &context, pixel),
            expected(&camera, point, &camera, point - moved),
            &format!("the object at {center:?}"),
        );
    }
}
