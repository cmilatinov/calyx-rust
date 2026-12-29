//! `texture` with a fake image tool.

#[path = "support/painted.rs"]
mod painted;

use calyx_gen::image::Wrap;
use calyx_gen::texture::{maps, texture, TextureFile};
use image::{Rgb, RgbImage};
use painted::{record, run};

/// A light surface with a dark groove around `at` in each direction.
fn grooves(x: u32, y: u32, at: u32) -> [u8; 3] {
    if x.abs_diff(at) < 6 || y.abs_diff(at) < 6 {
        [40; 3]
    } else {
        [180; 3]
    }
}

#[test]
fn a_groove_shows_in_every_map() {
    let text = "description = \"tiles\"\nmaterial = \"stone\"";
    let (folder, requests) = run(texture, "groove", text, &|x, y| grooves(x, y, 512)).unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].wrap, Wrap::All);
    let open = |name: &str| image::open(folder.join(name)).unwrap();

    let (flat, groove) = ((200, 200), (512, 200));
    let color = open("color.png").to_rgb8();
    assert!(color[flat][1] > color[groove][1] + 80);
    let height = open("height.png").to_luma16();
    assert!(height[flat][0] > height[groove][0] + 40_000);

    let normal = open("normal.png").to_rgb8();
    let at = |x: u32, y: u32| normal[(x, y)].0.map(i32::from);
    let [x, y, z] = at(200, 200);
    assert!((x - 128).abs() <= 1 && (y - 128).abs() <= 1 && z == 255);
    // The surface falls to the right into the groove, so it faces right
    // there, and left on the other side.
    assert!(at(506, 200)[0] > 150 && at(518, 200)[0] < 106);
    // Up the image is +Y: above the groove it falls downwards and faces down.
    assert!(at(200, 506)[1] < 106 && at(200, 518)[1] > 150);

    let orm = open("orm.png").to_rgb8();
    assert!(
        orm[groove][0] < orm[flat][0],
        "less light reaches the groove"
    );
    assert!(orm[groove][1] > orm[flat][1], "the groove is rougher");
    assert_eq!(orm[flat][2], 0, "stone is no metal");

    let tiled = open("tiled.png").to_rgb8();
    assert_eq!(tiled.dimensions(), (1536, 1536));
    for shift in [512, 1024] {
        assert_eq!(tiled[(256, 100)], tiled[(256 + shift, 100 + shift)]);
    }

    let record = record(&folder);
    assert_eq!(record["model"], "painter");
    assert_eq!(record["material"], "stone");
    assert_eq!(record["images"][0]["wrap"], "all");
}

/// The maps of `image` made of `material`.
fn made_of(material: &str, relief: f32, image: &RgbImage) -> calyx_gen::texture::Maps {
    let text = format!("description = \"x\"\nmaterial = \"{material}\"\nrelief = {relief:?}");
    maps(image, &toml::from_str::<TextureFile>(&text).unwrap(), None)
}

#[test]
fn metalness_follows_the_material() {
    let image = RgbImage::from_fn(128, 128, |x, y| Rgb(grooves(x, y, 64)));
    for (material, metalness) in [("metal", 255), ("painted_metal", 0), ("snow", 0)] {
        let orm = made_of(material, 1.0, &image).orm;
        assert!(orm.pixels().all(|pixel| pixel[2] == metalness));
    }
    let err = run(
        texture,
        "unknown",
        "description = \"x\"\nmaterial = \"cheese\"",
        &|_, _| [0; 3],
    );
    assert!(err.unwrap_err().contains("cheese"));
}

#[test]
fn a_negative_relief_raises_the_dark_parts() {
    let image = RgbImage::from_fn(128, 128, |x, y| Rgb(grooves(x, y, 64)));
    let height = made_of("stone", -1.0, &image).height;
    let at = |x: u32, y: u32| i32::from(height[(x, y)][0]);
    assert!(at(64, 20) > at(20, 20) + 35_000);
}

#[test]
fn baked_light_leaves_the_color_and_details_stay() {
    // Lit from the left, with fine lines.
    let image = RgbImage::from_fn(256, 256, |x, _| {
        let light = 1.0 + 0.5 * (x as f32 / 256.0 * std::f32::consts::TAU).cos();
        let line = if x % 8 < 4 { 120.0 } else { 90.0 };
        Rgb([(line * light) as u8; 3])
    });
    let color = made_of("wood", 1.0, &image).color;
    let mean = |image: &RgbImage, from: u32| {
        (from..from + 16)
            .map(|x| f32::from(image[(x, 128)][0]))
            .sum::<f32>()
            / 16.0
    };
    assert!(mean(&image, 0) > mean(&image, 120) + 80.0);
    assert!((mean(&color, 0) - mean(&color, 120)).abs() < 20.0);
    assert!(color[(121, 128)][0] > color[(125, 128)][0] + 15);
}

#[test]
fn no_map_has_a_seam_of_its_own() {
    // An image that tiles has the same maps wherever its edges are.
    let image = RgbImage::from_fn(128, 128, |x, y| Rgb(grooves(x, y, 40)));
    let moved = |image: &RgbImage| {
        RgbImage::from_fn(128, 128, |x, y| image[((x + 45) % 128, (y + 45) % 128)])
    };
    let (here, there) = (
        made_of("stone", 1.0, &image),
        made_of("stone", 1.0, &moved(&image)),
    );
    for (x, y, there) in there.height.enumerate_pixels() {
        let here = here.height[((x + 45) % 128, (y + 45) % 128)];
        assert!(here[0].abs_diff(there[0]) <= 256, "{here:?} {there:?}");
    }
    for (here, there) in [
        (&here.color, &there.color),
        (&here.normal, &there.normal),
        (&here.orm, &there.orm),
    ] {
        let expected = moved(here);
        for (a, b) in expected.pixels().zip(there.pixels()) {
            for channel in 0..3 {
                assert!(a[channel].abs_diff(b[channel]) <= 1);
            }
        }
    }
}
