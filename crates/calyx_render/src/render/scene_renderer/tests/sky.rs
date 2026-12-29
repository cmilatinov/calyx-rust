//! What a view shows and lights with a sky made from a marked panorama.

use super::*;
use image::{DynamicImage, Rgb, RgbImage};
use std::f32::consts::{PI, TAU};

/// The size of a panorama whose features are far wider than a texel.
pub(super) const COARSE: PanoramaSize = PanoramaSize {
    width: 1024,
    height: 512,
};
const VIEW_SIZE: u32 = 64;
const RED: Vec3 = Vec3::new(1.0, 0.0, 0.0);
const GREEN: Vec3 = Vec3::new(0.0, 1.0, 0.0);
const BLUE: Vec3 = Vec3::new(0.0, 0.0, 1.0);
const WHITE: Vec3 = Vec3::new(1.0, 1.0, 1.0);
/// Radius of the coloured spot around each axis of [`axis_spots`]' panorama.
const SPOT_RADIUS_DEG: f32 = 20.0;

/// A panorama's size in texels.
#[derive(Clone, Copy)]
pub(super) struct PanoramaSize {
    width: u32,
    height: u32,
}

/// A world axis and the colour of the panorama's spot around it.
struct AxisSpot {
    axis: Vec3,
    color: Vec3,
}

fn axis_spots() -> [AxisSpot; 6] {
    [
        (Vec3::x(), RED),
        (-Vec3::x(), GREEN),
        (Vec3::y(), BLUE),
        (-Vec3::y(), vec3(1.0, 1.0, 0.0)),
        (Vec3::z(), vec3(0.0, 1.0, 1.0)),
        (-Vec3::z(), vec3(1.0, 0.0, 1.0)),
    ]
    .map(|(axis, color)| AxisSpot { axis, color })
}

/// The world direction the panorama's pixel `x`, `y` shows, as
/// `docs/design/rendering/skies.md` defines it.
fn panorama_direction(x: u32, y: u32) -> Vec3 {
    let longitude = ((x as f32 + 0.5) / COARSE.width as f32 - 0.5) * TAU;
    let latitude = (0.5 - (y as f32 + 0.5) / COARSE.height as f32) * PI;
    vec3(
        latitude.cos() * longitude.cos(),
        latitude.sin(),
        -latitude.cos() * longitude.sin(),
    )
}

/// A sky made from the panorama of `size` whose pixel `x`, `y` has the colour
/// `pixel(x, y)`, lighting at intensity 1 and drawn behind the scene.
pub(super) fn panorama_sky(
    context: &Registries,
    size: PanoramaSize,
    pixel: impl Fn(u32, u32) -> Vec3,
) -> SceneEnvironment {
    let image = RgbImage::from_fn(size.width, size.height, |x, y| {
        let color = pixel(x, y);
        Rgb([color.x, color.y, color.z].map(|channel| (channel * 255.0).round() as u8))
    });
    let texture = Texture::from_image(context, "panorama", DynamicImage::ImageRgb8(image))
        .expect("the panorama should upload");
    let skybox = Skybox::new(context.render_context(), texture);
    SceneEnvironment {
        skybox: context
            .assets()
            .create_or_update("test/panorama".into(), skybox)
            .expect("the skybox should register"),
        intensity: 1.0,
        draw_sky: true,
    }
}

/// A camera at `position` looking along `direction`, with a 90 degree
/// square view.
fn camera_towards(position: Vec3, direction: Vec3) -> (Camera, Transform) {
    let up = if direction.y.abs() > 0.9 {
        Vec3::z()
    } else {
        Vec3::y()
    };
    (
        Camera::new(1.0, 90f32.to_radians(), 0.1, 200.0),
        Transform::from_components(
            position,
            UnitQuaternion::face_towards(&direction, &up),
            vec3(1.0, 1.0, 1.0),
        ),
    )
}

/// The renderer after one frame of `scene` under `sky`.
fn render_sky(
    context: &Registries,
    scene: &Scene,
    sky: &SceneEnvironment,
    (camera, transform): &(Camera, Transform),
) -> SceneRenderer {
    let mut renderer = SceneRenderer::new(
        context,
        SceneRendererOptions {
            samples: 1,
            ..Default::default()
        },
        (VIEW_SIZE, VIEW_SIZE),
    )
    .expect("scene renderer should load its assets");
    renderer.render_scene_base(
        &SceneView {
            environment: Some(sky.clone()),
            ..SceneView::new(camera, transform)
        },
        scene,
        None,
        None,
    );
    renderer
}

/// A perfect mirror.
pub(super) fn mirror_material(context: &Registries) -> AssetHandle<Material> {
    pbr_material_with(
        context,
        "test/mirror",
        vec![
            ("metallic", ShaderVariableValue::Float(1.0)),
            ("roughness", ShaderVariableValue::Float(0.0)),
        ],
    )
}

#[test]
fn a_sky_shows_its_panorama_the_same_way_round() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let render_context = context.render_context().clone();
    // Blue sky over white ground, and a red left half beside a green right
    // half between them.
    let sky = panorama_sky(&context, COARSE, |x, y| {
        if y < COARSE.height / 3 {
            BLUE
        } else if y > COARSE.height * 2 / 3 {
            WHITE
        } else if x < COARSE.width / 2 {
            RED
        } else {
            GREEN
        }
    });
    let scene = SceneBuilder::new(context.clone()).finish();
    let (left, middle, right) = (VIEW_SIZE / 4, VIEW_SIZE / 2, VIEW_SIZE * 3 / 4);

    let centre_view = camera_towards(Vec3::zeros(), Vec3::x());
    let renderer = render_sky(&context, &scene, &sky, &centre_view);
    let texel = |x, y| hdr_texel(&renderer, &render_context, (x, y));
    assert_near(texel(left, middle), RED, "left of the centre column");
    assert_near(texel(right, middle), GREEN, "right of the centre column");
    assert_near(texel(middle, 2), BLUE, "above the horizon");
    assert_near(texel(middle, VIEW_SIZE - 3), WHITE, "below the horizon");

    // Turned around, the image's right edge continues into its left edge.
    let seam_view = camera_towards(Vec3::zeros(), -Vec3::x());
    let renderer = render_sky(&context, &scene, &sky, &seam_view);
    let texel = |x, y| hdr_texel(&renderer, &render_context, (x, y));
    assert_near(texel(left, middle), GREEN, "left of the seam");
    assert_near(texel(right, middle), RED, "right of the seam");
}

#[test]
fn a_sky_lights_from_the_directions_it_shows() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let render_context = context.render_context().clone();
    let sky = panorama_sky(&context, COARSE, |x, y| {
        let direction = panorama_direction(x, y);
        axis_spots()
            .iter()
            .find(|spot| direction.dot(&spot.axis) > SPOT_RADIUS_DEG.to_radians().cos())
            .map_or(Vec3::zeros(), |spot| spot.color)
    });
    let mirror = mirror_material(&context);
    let diffuse = rough_grey(&context, "test/diffuse");
    let cube = context.assets().cube().expect("missing cube mesh");
    let cube_scene = |material| {
        let mut builder = SceneBuilder::new(context.clone());
        spawn_mesh(&mut builder, "cube", &cube, material, Vec3::zeros());
        builder.finish()
    };
    let empty_scene = SceneBuilder::new(context.clone()).finish();
    let mirror_scene = cube_scene(&mirror);
    let diffuse_scene = cube_scene(&diffuse);
    let center = (VIEW_SIZE / 2, VIEW_SIZE / 2);

    for AxisSpot { axis, color } in axis_spots() {
        let center_color = |scene: &Scene, camera: &(Camera, Transform)| {
            let renderer = render_sky(&context, scene, &sky, camera);
            hdr_texel(&renderer, &render_context, center)
        };
        let shown = center_color(&empty_scene, &camera_towards(Vec3::zeros(), axis));
        assert_near(shown, color, &format!("the background along {axis:?}"));

        // The cube's face towards the camera has the normal `axis`, so it
        // reflects and gathers the light from there.
        let facing_cube = camera_towards(axis * 1.5, -axis);
        let mirrored = center_color(&mirror_scene, &facing_cube);
        assert!(
            (mirrored - color).norm() < 0.05,
            "a mirror facing {axis:?} should show {color:?}, got {mirrored:?}"
        );
        let gathered = center_color(&diffuse_scene, &facing_cube);
        let hue = gathered / gathered.max();
        assert!(
            (hue - color).norm() < 0.3,
            "a rough face towards {axis:?} should be lit {color:?}, got {gathered:?}"
        );
    }
}

/// Every fifth pixel of the view in both directions, away from its edges.
fn probed_pixels() -> impl Iterator<Item = (u32, u32)> {
    let steps = || (2..VIEW_SIZE).step_by(5);
    steps().flat_map(move |y| steps().map(move |x| (x, y)))
}

/// The world direction the centre of `pixel` looks along.
fn pixel_direction((camera, transform): &(Camera, Transform), (x, y): (u32, u32)) -> Vec3 {
    let ndc = |pixel: u32| (pixel as f32 + 0.5) / VIEW_SIZE as f32 * 2.0 - 1.0;
    let view = vec4(
        ndc(x) / camera.projection[(0, 0)],
        -ndc(y) / camera.projection[(1, 1)],
        1.0,
        0.0,
    );
    (transform.matrix() * view).xyz().normalize()
}

/// The value of single-texel stripes, 0 on even texels and 1 on odd ones,
/// filtered linearly at `texel`, a position counted in texels from the image's
/// edge.
fn stripe(texel: f32) -> f32 {
    let from_even_center = (texel - 0.5).rem_euclid(2.0);
    1.0 - (from_even_center - 1.0).abs()
}

#[test]
fn a_sky_magnifies_its_panorama_smoothly_down_to_single_texels() {
    // Finer than 1024-texel cube faces could hold, in single-texel stripes:
    // red for the columns, green for the rows.
    const SIZE: PanoramaSize = PanoramaSize {
        width: 4096,
        height: 2048,
    };
    /// Shows a source texel on about one and a half pixels.
    const FIELD_OF_VIEW_DEG: f32 = 4.0;
    let assets = TestAssets::engine();
    let context = assets.registries();
    let render_context = context.render_context().clone();
    let sky = panorama_sky(&context, SIZE, |x, y| {
        vec3((x % 2) as f32, (y % 2) as f32, 0.0)
    });
    let scene = SceneBuilder::new(context.clone()).finish();

    for (what, towards, columns_resolve) in [
        ("the centre column", Vec3::x(), true),
        ("the seam", -Vec3::x(), true),
        // Columns crowd together at a pole, below a pixel.
        ("the pole", Vec3::y(), false),
    ] {
        let mut view = camera_towards(Vec3::zeros(), towards);
        view.0 = Camera::new(1.0, FIELD_OF_VIEW_DEG.to_radians(), 0.1, 200.0);
        let renderer = render_sky(&context, &scene, &sky, &view);
        for pixel in probed_pixels() {
            let direction = pixel_direction(&view, pixel);
            let longitude = (-direction.z).atan2(direction.x);
            let latitude = direction.y.atan2(direction.xz().norm());
            let column = stripe((0.5 + longitude / TAU) * SIZE.width as f32);
            let row = stripe((0.5 - latitude / PI) * SIZE.height as f32);
            let shown = hdr_texel(&renderer, &render_context, pixel);
            assert!(
                (shown.y - row).abs() < 0.1,
                "{what}, {pixel:?}: rows filter to {row}, got {shown:?}"
            );
            assert!(
                !columns_resolve || (shown.x - column).abs() < 0.1,
                "{what}, {pixel:?}: columns filter to {column}, got {shown:?}"
            );
        }
    }
}

#[test]
fn a_panorama_finer_than_the_view_is_averaged_instead_of_aliasing() {
    // An 8k checkerboard of single texels, seen by a view and gathered by
    // lighting maps too coarse for either to show a square of it.
    const SIZE: PanoramaSize = PanoramaSize {
        width: 8192,
        height: 4096,
    };
    let assets = TestAssets::engine();
    let context = assets.registries();
    let render_context = context.render_context().clone();
    let sky = panorama_sky(&context, SIZE, |x, y| Vec3::repeat(((x + y) % 2) as f32));
    let mirror = mirror_material(&context);
    let cube = context.assets().cube().expect("missing cube mesh");
    let mut builder = SceneBuilder::new(context.clone());
    spawn_mesh(&mut builder, "cube", &cube, &mirror, Vec3::zeros());
    let mirror_scene = builder.finish();
    let empty_scene = SceneBuilder::new(context.clone()).finish();

    for (what, scene) in [("the sky", &empty_scene), ("a mirror", &mirror_scene)] {
        let view = camera_towards(vec3(1.0, 0.0, 0.0), -Vec3::x());
        let renderer = render_sky(&context, scene, &sky, &view);
        for pixel in probed_pixels() {
            let shown = hdr_texel(&renderer, &render_context, pixel);
            assert!(
                shown.iter().all(|channel| (channel - 0.5).abs() < 0.05),
                "{what} at {pixel:?} should average to grey, got {shown:?}"
            );
        }
    }
}

#[test]
fn a_sky_lights_intensity_dims_its_light_and_not_the_sky() {
    // HDR skyboxes upload as Rgba32Float, which the editor's device filters
    // through FLOAT32_FILTERABLE.
    if !crate::test_support::test_render_context()
        .device()
        .features()
        .contains(wgpu::Features::FLOAT32_FILTERABLE)
    {
        eprintln!("skipping: the test adapter cannot filter Rgba32Float skyboxes");
        return;
    }
    let mut assets = TestAssets::engine();
    write_test_hdr(&assets.added_path("engine/skyboxes/test_sky.hdr"), 64);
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
    let camera = camera_towards(vec3(0.0, 0.0, -1.5), Vec3::z());

    for material in [
        rough_grey(&context, "test/diffuse"),
        mirror_material(&context),
    ] {
        // The cube at the centre of the view, and the sky in its corner.
        let shown_at = |intensity: f32| {
            let mut builder = SceneBuilder::new(context.clone());
            let sky = builder.spawn("sky");
            builder.add_component(
                sky,
                ComponentSkyLight {
                    intensity,
                    skybox: AssetRef::from_id(skybox_id),
                },
            );
            spawn_mesh(&mut builder, "cube", &cube, &material, Vec3::zeros());
            let scene = builder.finish();
            let renderer = render_lit(&context, &scene, &camera, 1, (VIEW_SIZE, VIEW_SIZE));
            let texel = |pixel| hdr_texel(&renderer, context.render_context(), pixel);
            (texel((VIEW_SIZE / 2, VIEW_SIZE / 2)), texel((2, 2)))
        };
        let (full_surface, full_sky) = shown_at(1.0);
        let (dim_surface, dim_sky) = shown_at(0.25);
        assert!(full_surface.min() > 0.02, "the sky lights the cube");
        assert!(full_sky.min() > 0.05, "the sky draws");
        assert_near(dim_surface, full_surface * 0.25, "the dimmed surface");
        assert_near(dim_sky, full_sky, "the sky behind it");
    }
}
