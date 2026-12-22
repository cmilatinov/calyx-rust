//! What a view shows and lights with a sky made from a marked panorama.

use super::*;
use image::{DynamicImage, Rgb, RgbImage};
use std::f32::consts::{PI, TAU};

const PANORAMA_WIDTH: u32 = 1024;
const PANORAMA_HEIGHT: u32 = PANORAMA_WIDTH / 2;
const VIEW_SIZE: u32 = 64;
const RED: Vec3 = Vec3::new(1.0, 0.0, 0.0);
const GREEN: Vec3 = Vec3::new(0.0, 1.0, 0.0);
const BLUE: Vec3 = Vec3::new(0.0, 0.0, 1.0);
const WHITE: Vec3 = Vec3::new(1.0, 1.0, 1.0);
/// Radius of the coloured spot around each axis of [`axis_spots`]' panorama.
const SPOT_RADIUS_DEG: f32 = 20.0;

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
    let longitude = ((x as f32 + 0.5) / PANORAMA_WIDTH as f32 - 0.5) * TAU;
    let latitude = (0.5 - (y as f32 + 0.5) / PANORAMA_HEIGHT as f32) * PI;
    vec3(
        latitude.cos() * longitude.cos(),
        latitude.sin(),
        -latitude.cos() * longitude.sin(),
    )
}

/// A sky made from the panorama whose pixel `x`, `y` has the colour
/// `pixel(x, y)`, lighting at intensity 1 and drawn behind the scene.
fn panorama_sky(context: &Registries, pixel: impl Fn(u32, u32) -> Vec3) -> SceneEnvironment {
    let image = RgbImage::from_fn(PANORAMA_WIDTH, PANORAMA_HEIGHT, |x, y| {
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
            environment: Some(sky.clone()),
            ..Default::default()
        },
        (VIEW_SIZE, VIEW_SIZE),
    )
    .expect("scene renderer should load its assets");
    renderer.render_scene_base(camera, transform, scene, None, None);
    renderer
}

#[test]
fn a_sky_shows_its_panorama_the_same_way_round() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let render_context = context.render_context().clone();
    // Blue sky over white ground, and a red left half beside a green right
    // half between them.
    let sky = panorama_sky(&context, |x, y| {
        if y < PANORAMA_HEIGHT / 3 {
            BLUE
        } else if y > PANORAMA_HEIGHT * 2 / 3 {
            WHITE
        } else if x < PANORAMA_WIDTH / 2 {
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
    let sky = panorama_sky(&context, |x, y| {
        let direction = panorama_direction(x, y);
        axis_spots()
            .iter()
            .find(|spot| direction.dot(&spot.axis) > SPOT_RADIUS_DEG.to_radians().cos())
            .map_or(Vec3::zeros(), |spot| spot.color)
    });
    let mirror = pbr_material_with(
        &context,
        "test/mirror",
        vec![
            ("metallic", ShaderVariableValue::Float(1.0)),
            ("roughness", ShaderVariableValue::Float(0.0)),
        ],
    );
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
