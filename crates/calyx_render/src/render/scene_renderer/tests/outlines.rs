//! The outlines of the hovered and selected objects, where other objects
//! stand in front of them.

use super::*;
use crate::component::ComponentPointLight;

const SIZE: (u32, u32) = (96, 96);

/// Which outline a test draws.
#[derive(Clone, Copy, Debug)]
enum Outline {
    Hovered,
    Selected,
}

/// The pixels of `scene` that the outline of `target` draws over.
fn outlined_pixels(
    renderer: &mut SceneRenderer,
    view: &SceneView,
    scene: &Scene,
    target: GameObject,
    outline: Outline,
) -> Vec<(u32, u32)> {
    let mut shot = |target: Option<Uuid>| {
        renderer.set_hovered_game_object(target.filter(|_| matches!(outline, Outline::Hovered)));
        renderer.set_selected_game_object(target.filter(|_| matches!(outline, Outline::Selected)));
        renderer.render_scene_base(view, scene, None, None);
        renderer.finalize_scene();
        read_scene_texture(renderer, renderer.asset_context.render_context())
    };
    let plain = shot(None);
    let outlined = shot(Some(scene.uuid(target)));
    outlined
        .enumerate_pixels()
        .filter(|(x, y, pixel)| *pixel != plain.get_pixel(*x, *y))
        .map(|(x, y, _)| (x, y))
        .collect()
}

/// Checks that a box in front of a larger one, at `front` relative to it,
/// leaves the outline of the larger one as it is without the box. With
/// `batched`, both merge into one static batch.
fn check_box_in_front(view: &SceneView, large: Vec3, front: Vec3, batched: bool) {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let cube = context.assets().cube().unwrap();
    let material = pbr_material(&context, "test/outlines");
    let scene = |with_front: bool| {
        let mut builder = SceneBuilder::new(context.clone());
        let mut spawn = |name, position, scale| {
            let object = spawn_box(&mut builder, name, &cube, &material, position, scale);
            if !batched {
                let uuid = builder.scene().uuid(object);
                keep_unbatched(&mut builder, uuid);
            }
            object
        };
        let target = spawn("large", Vec3::zeros(), large);
        if with_front {
            spawn("front", front, Vec3::repeat(1.0));
        }
        (builder.finish(), target)
    };
    let (alone, alone_target) = scene(false);
    let (covered, covered_target) = scene(true);
    let mut renderer = renderer(&context, 1, SIZE);
    for outline in [Outline::Hovered, Outline::Selected] {
        let expected = outlined_pixels(&mut renderer, view, &alone, alone_target, outline);
        assert!(!expected.is_empty(), "{outline:?}: the large box has one");
        let pixels = outlined_pixels(&mut renderer, view, &covered, covered_target, outline);
        assert_eq!(pixels, expected, "{outline:?}, batched: {batched}");
        // The box in front really hides a part of the large one.
        let hides = renderer.pick_game_object(SIZE.0 / 2, SIZE.1 / 2);
        assert_ne!(hides, Some(covered.uuid(covered_target)));
        assert!(hides.is_some());
    }
}

#[test]
fn an_outline_leaves_out_an_object_in_front_of_its_own() {
    let (camera, transform) = front_camera(1.0, 8.0);
    let view = SceneView::new(&camera, &transform);
    for batched in [false, true] {
        check_box_in_front(&view, vec3(5.0, 5.0, 1.0), vec3(0.0, 0.0, -2.0), batched);
    }
}

/// Where a box stands on the ground, the ground beside it is as near to the
/// camera as the box, or nearer.
#[test]
fn an_outline_of_the_ground_leaves_out_an_object_that_stands_on_it() {
    let camera = Camera::new(1.0, 60f32.to_radians(), 0.1, 200.0);
    let position = vec3(0.0, 8.0, -5.0);
    let transform = Transform::from_components(
        position,
        UnitQuaternion::face_towards(&-position, &vec3(0.0, 1.0, 0.0)),
        Vec3::repeat(1.0),
    );
    let view = SceneView::new(&camera, &transform);
    for batched in [false, true] {
        check_box_in_front(&view, vec3(6.0, 0.2, 6.0), vec3(0.0, 0.6, 0.0), batched);
    }
}

/// The object fills the view, so its own edges are all outside.
#[test]
fn an_outline_follows_the_edge_of_the_view_where_its_object_goes_on_past_it() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let cube = context.assets().cube().unwrap();
    let material = pbr_material(&context, "test/outlines_edge");
    let mut builder = SceneBuilder::new(context.clone());
    let mut spawn =
        |name, position, scale| spawn_box(&mut builder, name, &cube, &material, position, scale);
    let large = spawn("large", Vec3::zeros(), vec3(50.0, 50.0, 1.0));
    // Covers the middle of the view's left or right edge.
    spawn("front", vec3(-3.4, 0.0, -2.0), Vec3::repeat(1.0));
    let scene = builder.finish();
    let (camera, transform) = front_camera(1.0, 8.0);
    let view = SceneView::new(&camera, &transform);
    let mut renderer = renderer(&context, 1, SIZE);
    for outline in [Outline::Hovered, Outline::Selected] {
        let pixels = outlined_pixels(&mut renderer, &view, &scene, large, outline);
        let on_edge: Vec<_> = (0..SIZE.1)
            .flat_map(|y| (0..SIZE.0).map(move |x| (x, y)))
            .filter(|(x, y)| (*x).min(*y).min(SIZE.0 - 1 - x).min(SIZE.1 - 1 - y) < 4)
            .collect();
        let expected: Vec<_> = on_edge
            .iter()
            .copied()
            .filter(|(x, y)| renderer.pick_game_object(*x, *y) == Some(scene.uuid(large)))
            .collect();
        assert_eq!(pixels, expected, "{outline:?}");
        assert!(
            expected.len() < on_edge.len(),
            "{outline:?}: the front box covers a part of the edge"
        );
    }
}

#[test]
fn an_object_that_ends_just_inside_the_view_keeps_its_plain_outline() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let cube = context.assets().cube().unwrap();
    let material = pbr_material(&context, "test/outlines_near_edge");
    let mut builder = SceneBuilder::new(context.clone());
    // Ends between two and three pixels from each edge of the view.
    let scale = vec3(8.2, 8.2, 1.0);
    let object = spawn_box(&mut builder, "box", &cube, &material, Vec3::zeros(), scale);
    let scene = builder.finish();
    let (camera, transform) = front_camera(1.0, 8.0);
    let view = SceneView::new(&camera, &transform);
    let mut renderer = renderer(&context, 1, SIZE);
    for outline in [Outline::Hovered, Outline::Selected] {
        let pixels = outlined_pixels(&mut renderer, &view, &scene, object, outline);
        assert!(!pixels.is_empty(), "{outline:?}");
        assert!(
            renderer.pick_game_object(3, SIZE.1 / 2) == Some(scene.uuid(object)),
            "the box reaches to within four pixels of the edge"
        );
        for (x, y) in pixels {
            assert_eq!(
                renderer.pick_game_object(x, y),
                None,
                "{outline:?} at {x}, {y}"
            );
        }
    }
}

#[test]
fn two_objects_keep_their_own_outlines_where_one_covers_the_other() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let cube = context.assets().cube().unwrap();
    let material = pbr_material(&context, "test/outlines_both");
    let mut builder = SceneBuilder::new(context.clone());
    let mut spawn =
        |name, position, scale| spawn_box(&mut builder, name, &cube, &material, position, scale);
    let large = spawn("large", Vec3::zeros(), vec3(5.0, 5.0, 1.0));
    let front = spawn("front", vec3(0.0, 0.0, -2.0), Vec3::repeat(1.0));
    let scene = builder.finish();
    let (camera, transform) = front_camera(1.0, 8.0);
    let view = SceneView::new(&camera, &transform);
    let mut renderer = renderer(&context, 1, SIZE);
    let mut expected = outlined_pixels(&mut renderer, &view, &scene, large, Outline::Hovered);
    expected.extend(outlined_pixels(
        &mut renderer,
        &view,
        &scene,
        front,
        Outline::Selected,
    ));
    expected.sort_unstable_by_key(|(x, y)| (*y, *x));

    let mut shot = |hovered, selected| {
        renderer.set_hovered_game_object(hovered);
        renderer.set_selected_game_object(selected);
        renderer.render_scene_base(&view, &scene, None, None);
        renderer.finalize_scene();
        read_scene_texture(&renderer, context.render_context())
    };
    let plain = shot(None, None);
    let both = shot(Some(scene.uuid(large)), Some(scene.uuid(front)));
    let pixels: Vec<_> = both
        .enumerate_pixels()
        .filter(|(x, y, pixel)| *pixel != plain.get_pixel(*x, *y))
        .map(|(x, y, _)| (x, y))
        .collect();
    assert_eq!(pixels, expected);
}

#[test]
fn an_icons_outline_leaves_out_an_object_in_front_of_it() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let cube = context.assets().cube().unwrap();
    let material = pbr_material(&context, "test/outlines_icon");
    let scene = |with_front: bool| {
        let mut builder = SceneBuilder::new(context.clone());
        let light = builder.spawn("light");
        builder.add_component(light, ComponentPointLight::default());
        if with_front {
            // Over the left half of the icon.
            let position = vec3(-0.25, 0.0, -1.0);
            let scale = vec3(0.5, 0.25, 0.1);
            spawn_box(&mut builder, "front", &cube, &material, position, scale);
        }
        (builder.finish(), light)
    };
    let (alone, alone_light) = scene(false);
    let (covered, covered_light) = scene(true);
    let (camera, transform) = front_camera(1.0, 3.0);
    let view = SceneView {
        gizmos: Some(GizmoOptions::default()),
        ..SceneView::new(&camera, &transform)
    };
    let mut renderer = renderer(&context, 1, SIZE);
    for outline in [Outline::Hovered, Outline::Selected] {
        let whole = outlined_pixels(&mut renderer, &view, &alone, alone_light, outline);
        let visible = outlined_pixels(&mut renderer, &view, &covered, covered_light, outline);
        assert!(!visible.is_empty(), "{outline:?}");
        assert!(
            visible.len() < whole.len(),
            "{outline:?}: the box covers a part"
        );
        let stray: Vec<_> = visible
            .iter()
            .filter(|pixel| !whole.contains(pixel))
            .collect();
        assert!(stray.is_empty(), "{outline:?}: {stray:?}");
    }
}
