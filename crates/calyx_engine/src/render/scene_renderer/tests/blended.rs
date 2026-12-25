//! Alpha-blended PBR materials: what they blend over, their order, what they
//! leave out (depth, the G-buffer, shadows) and picking.

use super::*;
use crate::assets::material::MaterialBlendMode;

const SIZE: (u32, u32) = (64, 64);

/// A material with a black base color of `alpha` and `emission`, so with no
/// light it shades to its emission alone.
fn glowing(
    context: &Registries,
    name: &str,
    emission: [f32; 3],
    alpha: f32,
    blend_mode: MaterialBlendMode,
) -> AssetHandle<Material> {
    let [r, g, b] = emission;
    let material = pbr_material_with(
        context,
        name,
        vec![
            (
                "base_color_factor",
                ShaderVariableValue::Color([0.0, 0.0, 0.0, alpha]),
            ),
            ("emission_color", ShaderVariableValue::Color([r, g, b, 1.0])),
            ("emission_strength", ShaderVariableValue::Float(1.0)),
        ],
    );
    assert!(material.write().set_blend_mode(blend_mode));
    material
}

/// A camera on the positive z axis looking at the origin, the opposite of
/// [`front_camera`].
fn back_camera(distance: f32) -> (Camera, Transform) {
    let (camera, _) = front_camera(1.0, distance);
    let transform = Transform::from_components(
        vec3(0.0, 0.0, distance),
        UnitQuaternion::face_towards(&vec3(0.0, 0.0, -1.0), &vec3(0.0, 1.0, 0.0)),
        vec3(1.0, 1.0, 1.0),
    );
    (camera, transform)
}

fn texel_at(
    renderer: &SceneRenderer,
    context: &Registries,
    (camera, transform): &(Camera, Transform),
    point: Vec3,
) -> Vec3 {
    hdr_texel(
        renderer,
        context.render_context(),
        project(camera, transform, point, SIZE),
    )
}

#[test]
fn a_blended_mesh_blends_over_the_opaque_scene_and_hides_behind_nearer_surfaces() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let cube = context.assets().cube().expect("missing cube mesh");
    let opaque = MaterialBlendMode::Opaque;
    let wall = glowing(&context, "test/blend_wall", [0.0, 1.0, 0.0], 1.0, opaque);
    let front = glowing(&context, "test/blend_front", [0.0, 0.0, 1.0], 1.0, opaque);
    let ghost = glowing(
        &context,
        "test/blend_ghost",
        [1.0, 0.0, 0.0],
        0.25,
        MaterialBlendMode::Alpha,
    );
    let mut builder = SceneBuilder::new(context.clone());
    // The wall stands behind the ghost's left half only.
    spawn_box(
        &mut builder,
        "wall",
        &cube,
        &wall,
        vec3(-2.0, 0.0, 2.0),
        vec3(4.0, 4.0, 0.1),
    );
    spawn_box(
        &mut builder,
        "ghost",
        &cube,
        &ghost,
        Vec3::zeros(),
        vec3(2.0, 1.0, 1.0),
    );
    spawn_box(
        &mut builder,
        "front",
        &cube,
        &front,
        vec3(-0.6, 0.0, -1.5),
        Vec3::repeat(0.3),
    );
    let scene = builder.finish();
    let camera = front_camera(1.0, 5.0);
    let over_wall = vec3(-0.2, 0.0, -0.5);

    for samples in [1, 4] {
        if !renders_at(context.render_context(), samples) {
            continue;
        }
        let renderer = render_lit(&context, &scene, &camera, samples, SIZE);
        // One layer of red: the box's back faces do not blend in too.
        assert_near(
            texel_at(&renderer, &context, &camera, over_wall),
            vec3(0.25, 0.75, 0.0),
            &format!("a quarter of the ghost over the wall at {samples} samples"),
        );
        assert_near(
            texel_at(&renderer, &context, &camera, vec3(0.7, 0.0, -0.5)),
            vec3(0.25, 0.0, 0.0),
            &format!("a quarter of the ghost over the clear color at {samples} samples"),
        );
        assert_near(
            texel_at(&renderer, &context, &camera, vec3(-0.6, 0.0, -1.65)),
            vec3(0.0, 0.0, 1.0),
            &format!("the opaque box in front hides the ghost at {samples} samples"),
        );
        assert_eq!(
            renderer.gbuffer_drawn_instances(),
            2,
            "the ghost stays out of the G-buffer"
        );
    }

    // The scene depth under the ghost is the wall's.
    let renderer = render_lit(&context, &scene, &camera, 1, SIZE);
    let depth = |point: Vec3| {
        let (x, y) = project(&camera.0, &camera.1, point, SIZE);
        let texel = read_texel(
            context.render_context(),
            &renderer.targets.scene_depth_texture,
            (x, y),
        );
        f32::from_le_bytes(texel.try_into().expect("four bytes of depth"))
    };
    assert_eq!(
        depth(over_wall),
        depth(vec3(-0.6, 1.5, 1.95)),
        "a blended mesh writes no depth"
    );
}

#[test]
fn blended_meshes_draw_back_to_front_from_either_side() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let cube = context.assets().cube().expect("missing cube mesh");
    let blended = MaterialBlendMode::Alpha;
    let red = glowing(&context, "test/order_red", [1.0, 0.0, 0.0], 0.5, blended);
    let blue = glowing(&context, "test/order_blue", [0.0, 0.0, 1.0], 0.5, blended);
    let mut builder = SceneBuilder::new(context.clone());
    // Red, blue, red along z: one material on both sides of the other, so no
    // order by material is right.
    for (material, z) in [(&red, -1.5), (&blue, 0.0), (&red, 1.5)] {
        spawn_box(
            &mut builder,
            "layer",
            &cube,
            material,
            vec3(0.0, 0.0, z),
            vec3(2.0, 2.0, 0.1),
        );
    }
    // A fourth layer nearest the front camera, so the two sides differ.
    spawn_box(
        &mut builder,
        "layer",
        &cube,
        &blue,
        vec3(0.0, 0.0, -2.5),
        vec3(2.0, 2.0, 0.1),
    );
    let scene = builder.finish();
    let center = Vec3::zeros();
    // Front to back each layer keeps half of what the ones before it let by.
    for (camera, expected, side) in [
        (
            front_camera(1.0, 6.0),
            vec3(0.25 + 0.0625, 0.0, 0.5 + 0.125),
            "front: blue, red, blue, red",
        ),
        (
            back_camera(6.0),
            vec3(0.5 + 0.125, 0.0, 0.25 + 0.0625),
            "back: red, blue, red, blue",
        ),
    ] {
        let renderer = render_lit(&context, &scene, &camera, 1, SIZE);
        assert_near(
            texel_at(&renderer, &context, &camera, center),
            expected,
            side,
        );
    }
}

#[test]
fn a_material_starts_blending_and_fades_at_runtime() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let cube = context.assets().cube().expect("missing cube mesh");
    let material = glowing(
        &context,
        "test/fading",
        [1.0, 0.0, 0.0],
        0.5,
        MaterialBlendMode::Opaque,
    );
    let mut builder = SceneBuilder::new(context.clone());
    let ghost = spawn_mesh(&mut builder, "ghost", &cube, &material, Vec3::zeros());
    let scene = builder.finish();
    let camera = front_camera(1.0, 5.0);
    let mut renderer = render_lit(&context, &scene, &camera, 1, SIZE);
    let front = vec3(0.0, 0.0, -0.5);
    assert_near(
        texel_at(&renderer, &context, &camera, front),
        vec3(1.0, 0.0, 0.0),
        "an opaque material ignores its alpha",
    );

    // The scene does not change below, only the material.
    let mut render = |edit: &dyn Fn(&mut Material)| {
        edit(&mut material.write());
        renderer.render_scene_base(&SceneView::new(&camera.0, &camera.1), &scene, None, None);
        renderer.finalize_scene();
        let (x, y) = project(&camera.0, &camera.1, front, SIZE);
        (
            texel_at(&renderer, &context, &camera, front),
            renderer.pick_game_object(x, y),
        )
    };
    let color = |color: [f32; 4]| {
        move |material: &mut Material| {
            assert!(material.set_variable("base_color_factor", ShaderVariableValue::Color(color)));
        }
    };
    let mode = |mode: MaterialBlendMode| {
        move |material: &mut Material| assert!(material.set_blend_mode(mode))
    };
    let (blended, picked) = render(&mode(MaterialBlendMode::Alpha));
    assert_near(blended, vec3(0.5, 0.0, 0.0), "blended at half alpha");
    assert_eq!(picked, Some(ghost));
    let (faded, _) = render(&color([0.0, 0.0, 0.0, 0.1]));
    assert_near(faded, vec3(0.1, 0.0, 0.0), "faded to a tenth");
    let (gone, picked) = render(&color([0.0, 0.0, 0.0, 0.0]));
    assert_near(gone, Vec3::zeros(), "faded out");
    assert_eq!(picked, Some(ghost), "picking takes the whole mesh");
    let (opaque, _) = render(&mode(MaterialBlendMode::Opaque));
    assert_near(opaque, vec3(1.0, 0.0, 0.0), "opaque again");
}

#[test]
fn a_blended_mesh_is_lit_and_shadowed_and_casts_no_shadow() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let cube = context.assets().cube().expect("missing cube mesh");
    let half_grey = |name: &str| {
        let material = rough_grey(&context, name);
        {
            let mut material = material.write();
            assert!(material.set_blend_mode(MaterialBlendMode::Alpha));
            assert!(material.set_variable(
                "base_color_factor",
                ShaderVariableValue::Color([0.5, 0.5, 0.5, 0.5])
            ));
        }
        material
    };
    let camera = overhead_camera();
    // `spawn_sun`'s sun: intensity 3 travelling along (1, -1, 0).
    let l = vec3(-1.0, 1.0, 0.0).normalize();
    let v = (camera.1.position - BOX_LIT).normalize();
    let lit = 3.0 * rough_grey_radiance(Vec3::y(), v, l);

    // A blended ground under an opaque box, over the black clear color.
    let mut builder = SceneBuilder::new(context.clone());
    spawn_box(
        &mut builder,
        "ground",
        &cube,
        &half_grey("test/blend_ground"),
        Vec3::zeros(),
        vec3(8.0, 0.1, 8.0),
    );
    let occluder = rough_grey(&context, "test/blend_occluder");
    sun_over_box(&mut builder, &context, &cube, &occluder);
    let scene = builder.finish();
    let renderer = render_lit(&context, &scene, &camera, 1, SIZE);
    assert_radiance(
        texel_at(&renderer, &context, &camera, BOX_LIT),
        0.5 * lit,
        "half of the sun's light on the blended ground",
    );
    assert!(
        texel_at(&renderer, &context, &camera, BOX_SHADOW).max() < 0.005,
        "the opaque box shadows the blended ground"
    );

    // An opaque ground under a blended box.
    let mut builder = SceneBuilder::new(context.clone());
    spawn_rough_ground(&mut builder, &context);
    sun_over_box(&mut builder, &context, &cube, &half_grey("test/blend_box"));
    let scene = builder.finish();
    let renderer = render_lit(&context, &scene, &camera, 1, SIZE);
    let v = (camera.1.position - BOX_SHADOW).normalize();
    assert_radiance(
        texel_at(&renderer, &context, &camera, BOX_SHADOW),
        3.0 * rough_grey_radiance(Vec3::y(), v, l),
        "the ground where an opaque box would shadow it",
    );
}

#[test]
fn a_blended_mesh_blends_over_the_sky() {
    if !crate::test_support::test_render_context()
        .device()
        .features()
        .contains(wgpu::Features::FLOAT32_FILTERABLE)
    {
        eprintln!("skipping: the test adapter cannot filter Rgba32Float skyboxes");
        return;
    }
    let assets = TestAssets::engine().copied();
    write_test_hdr(
        &assets.engine_root().join("engine/skyboxes/test_sky.hdr"),
        64,
    );
    let context = assets.registries();
    let skybox_id = context
        .assets()
        .asset_id("engine/skyboxes/test_sky")
        .expect("test skybox should have metadata");
    context
        .assets()
        .load_by_id::<Skybox>(skybox_id)
        .expect("the skybox loads");
    let cube = context.assets().cube().expect("missing cube mesh");
    let ghost = glowing(
        &context,
        "test/blend_sky",
        [0.0, 0.0, 0.0],
        0.0,
        MaterialBlendMode::Alpha,
    );
    let mut builder = SceneBuilder::new(context.clone());
    let sky = builder.spawn("sky");
    builder.add_component(
        sky,
        ComponentSkyLight {
            skybox: AssetRef::from_id(skybox_id),
            ..Default::default()
        },
    );
    spawn_mesh(&mut builder, "ghost", &cube, &ghost, Vec3::zeros());
    let scene = builder.finish();
    let camera = front_camera(1.0, 5.0);
    let mut renderer = render_lit(&context, &scene, &camera, 1, SIZE);
    let sky = hdr_texel(&renderer, context.render_context(), (2, 2));
    assert!(sky.min() > 0.05, "the sky draws, got {sky:?}");
    let front = vec3(0.0, 0.0, -0.5);
    assert_near(
        texel_at(&renderer, &context, &camera, front),
        sky,
        "a faded-out mesh shows the sky",
    );

    // Opaque black at alpha 1 but for the sky's reflection, half of it and
    // half the sky at alpha 0.5.
    let mut at_alpha = |alpha: f32| {
        assert!(ghost.write().set_variable(
            "base_color_factor",
            ShaderVariableValue::Color([0.0, 0.0, 0.0, alpha])
        ));
        renderer.render_scene_base(&SceneView::new(&camera.0, &camera.1), &scene, None, None);
        renderer.finalize_scene();
        texel_at(&renderer, &context, &camera, front)
    };
    let covered = at_alpha(1.0);
    assert_near(at_alpha(0.5), (covered + sky) * 0.5, "half over the sky");
}
