//! Which level of detail each view draws, and that every pass draws the same one.

use super::*;
use crate::assets::mesh::MeshLods;
use crate::profiler;

const SIZE: (u32, u32) = (64, 64);
/// Distances at which [`halves_mesh`] covers more and less than a quarter of [`front_camera`]'s height.
const NEAR: f32 = 4.0;
const FAR: f32 = 16.0;
/// Triangles of the levels of [`halves_mesh`].
const FULL: u64 = 16;
const SIMPLE: u64 = 4;

/// A rectangle in the XY plane from `x` to `x + 1` and from -1 to 1, seen from both sides, cut into
/// `cells` by `cells` cells.
fn rectangle(x: f32, cells: u32) -> Mesh {
    let mut mesh = Mesh::new();
    for row in 0..=cells {
        for column in 0..=cells {
            let along = |index: u32| index as f32 / cells as f32;
            mesh.vertices
                .push(vec3(x + along(column), 2.0 * along(row) - 1.0, 0.0));
            mesh.normals.push(vec3(0.0, 0.0, -1.0));
        }
    }
    for row in 0..cells {
        for column in 0..cells {
            let a = row * (cells + 1) + column;
            let (b, c, d) = (a + 1, a + cells + 1, a + cells + 2);
            mesh.indices.extend([a, b, c, c, b, d]);
            mesh.indices.extend([a, c, b, c, d, b]);
        }
    }
    mesh
}

/// A mesh whose detailed level is its left half and whose simple level is its right half, so
/// the drawn half tells the level.
fn halves_mesh(context: &Registries) -> AssetHandle<Mesh> {
    let mut mesh = rectangle(-1.0, 2);
    mesh.lods = Some(MeshLods {
        levels: vec![rectangle(0.0, 1)],
        center: Vec3::zeros(),
        radius: 1.0,
    });
    context
        .assets()
        .create_or_update("test/halves".into(), mesh)
        .unwrap()
}

fn draw(renderer: &mut SceneRenderer, (camera, transform): &(Camera, Transform), scene: &Scene) {
    renderer.render_scene_base(&SceneView::new(camera, transform), scene, None, None);
    renderer.finalize_scene();
}

/// What a render of `scene` from `distance` counted.
fn counts(context: &Registries, scene: &Scene, distance: f32) -> RenderCounts {
    let options = SceneRendererOptions {
        shadows: true,
        object_ids: false,
        ..Default::default()
    };
    let mut renderer = SceneRenderer::new(context, options, SIZE).unwrap();
    draw(&mut renderer, &front_camera(1.0, distance), scene);
    renderer.render_counts().expect("the profiler records")
}

#[test]
fn a_far_object_draws_fewer_triangles_than_a_near_one_in_the_view_and_its_shadows() {
    let _capture = profiler::CAPTURE.lock();
    let request = profiler::request_capture();
    profiler::new_frame();
    let assets = TestAssets::engine();
    let context = assets.registries();
    let material = pbr_material(&context, "test/lods");
    let mut builder = SceneBuilder::new(context.clone());
    spawn_mesh(
        &mut builder,
        "halves",
        &halves_mesh(&context),
        &material,
        Vec3::zeros(),
    );
    spawn_sun(&mut builder, vec3(0.0, -1.0, 1.0));
    let scene = builder.finish();

    let near = counts(&context, &scene, NEAR);
    let far = counts(&context, &scene, FAR);
    drop(request);
    profiler::new_frame();

    // The view and each cascade draw the object. The lighting and the tone mapping are a triangle
    // each.
    let draws = 1 + SHADOW_CASCADE_COUNT as u64;
    assert_eq!(near.triangles, FULL * draws + 2);
    assert_eq!(far.triangles, SIMPLE * draws + 2);
    assert_eq!(near.draw_calls, far.draw_calls);
}

#[test]
fn views_sharing_a_collection_light_pick_and_outline_the_level_of_their_own_distance() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let render_context = context.render_context().clone();
    let material = pbr_material(&context, "test/lods_picked");
    let mut builder = SceneBuilder::new(context.clone());
    let uuid = spawn_mesh(
        &mut builder,
        "halves",
        &halves_mesh(&context),
        &material,
        Vec3::zeros(),
    );
    let scene = builder.finish();
    let mut draws = DrawCollection::new(&context).unwrap();
    draws.collect(&scene);

    for (distance, drawn, absent) in [(NEAR, -0.5, 0.5), (FAR, 0.5, -0.5)] {
        let (camera, transform) = front_camera(1.0, distance);
        let view = SceneView::new(&camera, &transform);
        let mut renderer = renderer(&context, 1, SIZE);
        let mut shot = |selected| {
            renderer.set_selected_game_object(selected);
            renderer.render_scene_with(&draws, &view, &scene, None, None);
            renderer.finalize_scene();
            read_scene_texture(&renderer, &render_context)
        };
        let plain = shot(None);
        let outlined = shot(Some(uuid));

        let pixel = |x| project(&camera, &transform, vec3(x, 0.0, 0.0), SIZE);
        let (drawn, absent) = (pixel(drawn), pixel(absent));
        let background = plain.get_pixel(0, 0);
        assert_ne!(plain.get_pixel(drawn.0, drawn.1), background);
        assert_eq!(plain.get_pixel(absent.0, absent.1), background);
        assert_eq!(renderer.pick_game_object(drawn.0, drawn.1), Some(uuid));
        assert_eq!(renderer.pick_game_object(absent.0, absent.1), None);

        // The outline surrounds the half that is drawn: its middle is where that half's is.
        let columns: Vec<u32> = outlined
            .enumerate_pixels()
            .filter(|(x, y, pixel)| *pixel != plain.get_pixel(*x, *y))
            .map(|(x, _, _)| x)
            .collect();
        let (left, right) = (columns.iter().min(), columns.iter().max());
        let middle = (left.unwrap() + right.unwrap()) / 2;
        assert!(
            middle.abs_diff(drawn.0) <= 1,
            "at {distance}: {columns:?} is not around {}",
            drawn.0
        );
    }
}

#[test]
fn objects_at_mixed_distances_make_one_batch_per_level_and_foliage_keeps_the_detailed_one() {
    let _capture = profiler::CAPTURE.lock();
    let request = profiler::request_capture();
    profiler::new_frame();
    let assets = TestAssets::engine();
    let context = assets.registries();
    let mesh = halves_mesh(&context);
    let material = pbr_material(&context, "test/lods_mixed");
    let mut builder = SceneBuilder::new(context.clone());
    for (index, z) in [0.0, 40.0, 1.0, 41.0, 2.0].into_iter().enumerate() {
        let name = format!("object_{index}");
        spawn_mesh(&mut builder, &name, &mesh, &material, vec3(0.0, 0.0, z));
    }
    let objects = counts(&context, &builder.finish(), NEAR);
    assert_eq!(objects.triangles, 3 * FULL + 2 * SIMPLE + 2);
    assert_eq!(objects.draw_calls, 2 + 2, "a draw for each level");
    assert_eq!(objects.static_batches_drawn, 0);

    let mut source = SceneBuilder::new(context.clone());
    let root = source.spawn("prefab root");
    source.add_component(
        root,
        ComponentMesh {
            mesh: AssetRef::from_id(mesh.id()),
            material: AssetRef::from_id(material.id()),
            ..Default::default()
        },
    );
    let prefab = context
        .assets()
        .create_or_update(
            "test/lods_prefab".into(),
            source.scene().create_prefab(root),
        )
        .unwrap();
    let mut builder = SceneBuilder::new(context.clone());
    let owner = builder.spawn("foliage");
    builder.add_component(
        owner,
        ComponentFoliage {
            prefabs: vec![AssetRef::from_id(prefab.id())],
            area: glm::vec2(1.0, 1.0),
            density: 1.0,
            ..Default::default()
        },
    );
    let foliage = counts(&context, &builder.finish(), 40.0);
    drop(request);
    profiler::new_frame();
    assert_eq!(foliage.triangles, FULL + 2);
}
