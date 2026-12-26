//! `sky` with a fake image tool.

#[path = "support/painted.rs"]
mod painted;

use std::f32::consts::{PI, TAU};

use calyx_gen::image::Wrap;
use calyx_gen::sky::sky;
use image::Rgb32FImage;
use painted::{record, run};

const WIDTH: f32 = 2048.0;
const HEIGHT: f32 = 1024.0;

/// Where the painted sun is, and its horizon.
const SUN: (f32, f32) = (1500.0, 400.0);
const HORIZON: u32 = 600;

/// Blue sky with a sun of `radius` pixels and an orange glow around it, over
/// dark ground.
fn sky_with_sun(disc: [u8; 3], radius: f32, x: u32, y: u32) -> [u8; 3] {
    let from_sun = (x as f32 - SUN.0).hypot(y as f32 - SUN.1);
    if y >= HORIZON {
        [60, 50, 40]
    } else if from_sun < radius {
        disc
    } else if from_sun < radius + 35.0 {
        [250, 200, 120]
    } else {
        [70, 120, 190]
    }
}

fn sunny(x: u32, y: u32) -> [u8; 3] {
    sky_with_sun([255; 3], 25.0, x, y)
}

/// The direction that a point of a panorama shows, by
/// `docs/design/rendering/skies.md`.
fn direction(x: f32, y: f32) -> [f32; 3] {
    let longitude = (x / WIDTH - 0.5) * TAU;
    let latitude = (0.5 - y / HEIGHT) * PI;
    [
        latitude.cos() * longitude.cos(),
        latitude.sin(),
        -latitude.cos() * longitude.sin(),
    ]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// The light from the panorama's pixels that `counts` accepts on a surface
/// facing `normal`, per color channel.
fn light_on(
    normal: [f32; 3],
    radiance: &Rgb32FImage,
    counts: impl Fn([f32; 3]) -> bool,
) -> [f32; 3] {
    let mut light = [0.0; 3];
    for (x, y, pixel) in radiance.enumerate_pixels() {
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        let from = direction(x, y);
        if !counts(from) {
            continue;
        }
        let solid_angle = (TAU / WIDTH) * (PI / HEIGHT) * (y / HEIGHT * PI).sin();
        for channel in 0..3 {
            light[channel] += pixel[channel] * dot(from, normal).max(0.0) * solid_angle;
        }
    }
    light
}

/// What Calyx's ACES tone mapping shows for a scene color, as in
/// `engine/shaders/postprocess/tonemap.wgsl`.
fn tone_mapped(color: [f32; 3]) -> [f32; 3] {
    let apply = |matrix: [[f32; 3]; 3], color: [f32; 3]| matrix.map(|row| dot(row, color));
    let color = apply(
        [
            [0.59719, 0.35458, 0.04823],
            [0.07600, 0.90834, 0.01566],
            [0.02840, 0.13383, 0.83777],
        ],
        color,
    );
    let fitted = color
        .map(|v| (v * (v + 0.0245786) - 0.000090537) / (v * (0.983729 * v + 0.432951) + 0.238081));
    apply(
        [
            [1.60475, -0.53108, -0.07367],
            [-0.10208, 1.10813, -0.00605],
            [-0.00327, -0.07276, 1.07602],
        ],
        fitted,
    )
}

fn floats(value: &serde_json::Value) -> [f32; 3] {
    [0, 1, 2].map(|index| value[index].as_f64().unwrap() as f32)
}

#[test]
fn a_sky_lights_from_its_sun() {
    let text = "description = \"clear sky\"";
    let (folder, requests) = run(sky, "sunny", text, &sunny).unwrap();
    assert_eq!(requests[0].wrap, Wrap::LeftRight);
    assert!(requests[0].reference.is_some());
    assert!(!folder.join("layout.png").exists());

    let shown = image::open(folder.join("panorama.png")).unwrap().to_rgb8();
    let radiance = image::open(folder.join("sky.exr")).unwrap();
    assert_eq!(radiance.color(), image::ColorType::Rgb32F);
    let radiance = radiance.to_rgb32f();
    assert_eq!(radiance.dimensions(), (2048, 1024));
    assert_eq!(shown.dimensions(), (2048, 1024));

    // The horizon is in the middle now, and the sun moved with the sky.
    assert!(shown[(100, 508)][2] > 150 && shown[(100, 516)][2] < 80);
    let sun_row = SUN.1 / HORIZON as f32 * 512.0;
    let sun = direction(SUN.0, sun_row);

    let record = record(&folder);
    let light = &record["directional_light"];
    let towards = floats(&light["towards"]);
    assert!(
        dot(sun, towards) > 2.0_f32.to_radians().cos(),
        "{towards:?}"
    );
    // Rotated about X and then about Y, the light's +Z axis points away from
    // the sun.
    let [pitch, yaw, _] = floats(&light["rotation_euler_deg"]).map(f32::to_radians);
    let shines = [
        pitch.cos() * yaw.sin(),
        -pitch.sin(),
        pitch.cos() * yaw.cos(),
    ];
    assert!(dot(shines, towards) < -0.9999, "{shines:?}");
    let color = floats(&light["color"]);
    assert!(
        color[0] == 255.0 && color[1] < 230.0 && color[2] < color[1],
        "{color:?}"
    );

    // A surface towards the sun gets more light from the sky than one that
    // faces away.
    let level = |x: f32, z: f32| [x / x.hypot(z), 0.0, z / x.hypot(z)];
    let bright = light_on(level(sun[0], sun[2]), &radiance, |_| true);
    let dark = light_on(level(-sun[0], -sun[2]), &radiance, |_| true);
    assert!(bright[0] > dark[0] * 1.2, "{bright:?} {dark:?}");

    // The disc is brighter than 1.
    let disc = radiance[(SUN.0 as u32, sun_row as u32)];
    assert!(disc.0.iter().all(|channel| *channel > 3.0), "{disc:?}");
}

#[test]
fn the_disc_and_the_light_give_the_sun_together() {
    // The model often draws an area this wide around the sun.
    const RADIUS: f32 = 70.0;
    let brightness = |light: [f32; 3]| dot(light, [0.2126, 0.7152, 0.0722]);
    let text = "description = \"clear sky\"";
    for (name, disc) in [("white sun", [255; 3]), ("warm sun", [255, 245, 200])] {
        let paint = |x, y| sky_with_sun(disc, RADIUS, x, y);
        let (folder, _) = run(sky, name, text, &paint).unwrap();
        let radiance = image::open(folder.join("sky.exr")).unwrap().to_rgb32f();
        let light = &record(&folder)["directional_light"];

        // The engine multiplies the color by the intensity.
        let color = floats(&light["color"]).map(|channel| channel / 255.0);
        let from_light = brightness(color) * light["intensity"].as_f64().unwrap() as f32;
        // What the sky has above a radiance of 1 is the disc and its glow.
        let mut above = radiance.clone();
        for pixel in above.pixels_mut() {
            pixel.0 = [(brightness(pixel.0) - 1.0).max(0.0); 3];
        }
        let from_disc = light_on(floats(&light["towards"]), &above, |_| true)[0];
        let on_ground = brightness(light_on([0.0, 1.0, 0.0], &radiance, |_| true));

        assert!(
            from_disc > from_light * 0.1,
            "{name}: {from_disc} {from_light}"
        );
        let sun = from_disc + from_light;
        assert!(
            (sun / on_ground - 3.0).abs() < 0.05,
            "{name}: {sun} {on_ground}"
        );
    }
}

#[test]
fn calyx_shows_the_sky_as_it_was_painted() {
    let text = "description = \"clear sky\"\nhorizon = 0.5";
    let (folder, _) = run(sky, "tone mapping", text, &sunny).unwrap();
    let radiance = image::open(folder.join("sky.exr")).unwrap().to_rgb32f();
    for (x, y, painted) in [(100, 300, [70, 120, 190]), (100, 700, [60, 50, 40])] {
        let shown = tone_mapped(radiance[(x, y)].0);
        for channel in 0..3 {
            let expected = calyx_gen::plane::from_srgb(painted[channel]);
            assert!((shown[channel] - expected).abs() < 0.005, "{shown:?}");
        }
    }
}

#[test]
fn an_overcast_sky_has_no_light_for_a_sun() {
    // Plain grey, grey with specks as bright as a sun, and all white.
    let speck = |x: u32, y: u32| x % 200 < 2 && y % 100 < 2;
    let skies: [&dyn Fn(u32, u32) -> u8; 3] = [
        &|_, _| 180,
        &|x, y| if speck(x, y) { 255 } else { 180 },
        &|_, _| 255,
    ];
    for grey in skies {
        let light = light_for("overcast", &|x, y| [grey(x, y); 3]);
        assert!(light.is_null(), "{light}");
    }
}

/// The directional light of a sky that `above` paints, over dark ground.
fn light_for(name: &str, above: &dyn Fn(u32, u32) -> [u8; 3]) -> serde_json::Value {
    let text = "description = \"sky\"\nhorizon = 0.5";
    let paint = |x: u32, y: u32| if y < 512 { above(x, y) } else { [60, 50, 40] };
    let (folder, _) = run(sky, name, text, &paint).unwrap();
    record(&folder)["directional_light"].clone()
}

/// The direction at `elevation` and `azimuth` in degrees.
fn at(elevation: f32, azimuth: f32) -> [f32; 3] {
    direction(
        (azimuth / 360.0 + 0.5) * WIDTH,
        (0.5 - elevation / 180.0) * HEIGHT,
    )
}

/// How many degrees the light is off for a white sun of `radius` degrees at
/// `sun` in a blue sky, with a flat cloud of grey `cloud` that is much wider.
fn degrees_off(name: &str, sun: [f32; 3], radius: f32, cloud: u8) -> f32 {
    let within = |x: u32, y: u32, centre: [f32; 3], radius: f32| {
        dot(direction(x as f32 + 0.5, y as f32 + 0.5), centre) > radius.to_radians().cos()
    };
    let light = light_for(name, &|x, y| {
        if within(x, y, sun, radius) {
            [255; 3]
        } else if within(x, y, at(30.0, -90.0), 20.0) {
            [cloud; 3]
        } else {
            [70, 120, 190]
        }
    });
    dot(floats(&light["towards"]), sun)
        .min(1.0)
        .acos()
        .to_degrees()
}

#[test]
fn a_wide_bright_cloud_is_not_the_sun() {
    for (radius, cloud) in [(0.5, 218), (2.0, 218), (4.0, 243)] {
        let off = degrees_off("cloud", at(40.0, 60.0), radius, cloud);
        assert!(
            off < 0.5,
            "radius {radius}, cloud {cloud}: {off} degrees off"
        );
    }
}

#[test]
fn haze_below_a_low_sun_is_not_the_sun() {
    // Colors of a generated arctic sky, whose haze joins the sun to the
    // horizon and is wider than the sun.
    let sun = at(17.0, 10.0);
    let light = light_for("haze", &|x, y| {
        let seen = direction(x as f32 + 0.5, y as f32 + 0.5);
        if dot(seen, sun) > 7.0_f32.to_radians().cos() {
            [255; 3]
        } else if seen[1] < 0.2 && seen[0] > 0.5 {
            [255, 254, 234]
        } else {
            [70, 120, 190]
        }
    });
    let off = dot(floats(&light["towards"]), sun)
        .min(1.0)
        .acos()
        .to_degrees();
    assert!(off < 0.5, "{off} degrees off");
}

#[test]
fn a_low_or_wide_sun_is_found_at_its_centre() {
    for (elevation, radius) in [
        (0.0, 2.0),
        (2.0, 2.0),
        (3.0, 4.0),
        (5.0, 2.0),
        (40.0, 12.0),
        (40.0, 20.0),
        (40.0, 30.0),
    ] {
        let off = degrees_off("placed sun", at(elevation, 60.0), radius, 200);
        assert!(
            off < 0.5,
            "elevation {elevation}, radius {radius}: {off} degrees off"
        );
    }
}

#[test]
fn a_pole_has_one_color() {
    // A strip along the top edge, as the model draws it, over stripes that
    // would meet in a star.
    let paint = |x: u32, y: u32| match y {
        0..20 => [255, 0, 0],
        _ if x % 256 < 128 => [0, 0, 100],
        _ => [0, 0, 140],
    };
    let text = "description = \"sky\"\nhorizon = 0.5";
    let (folder, _) = run(sky, "pole", text, &paint).unwrap();
    let shown = image::open(folder.join("panorama.png")).unwrap().to_rgb8();
    let first = shown[(0, 0)];
    for x in 0..2048 {
        for channel in 0..3 {
            assert!(shown[(x, 0)][channel].abs_diff(first[channel]) <= 1);
        }
        assert_eq!(shown[(x, 10)][0], 0);
    }
}

#[test]
fn a_horizon_outside_the_image_is_refused() {
    let text = "description = \"sky\"\nhorizon = 1.5";
    let err = run(sky, "horizon", text, &sunny).unwrap_err();
    assert!(err.contains("horizon"), "{err}");
}
