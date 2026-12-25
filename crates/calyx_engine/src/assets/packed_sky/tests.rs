use image::ImageFormat;

use super::*;
use crate::assets::texture::image_reader;

/// An `.hdr` file of `width` pixels a row with the shared-exponent `pixels`.
fn hdr(width: usize, pixels: &[[u8; 4]]) -> DynamicImage {
    let height = pixels.len() / width;
    let mut file = format!("#?RADIANCE\n\n-Y {height} +X {width}\n").into_bytes();
    file.extend(pixels.as_flattened());
    decode(&file, "sky.hdr")
}

/// `image` as an `.exr` file gives it.
fn exr(image: impl Into<DynamicImage>) -> DynamicImage {
    let mut file = std::io::Cursor::new(Vec::new());
    let image = image.into();
    image.write_to(&mut file, ImageFormat::OpenExr).unwrap();
    decode(file.get_ref(), "sky.exr")
}

fn decode(file: &[u8], name: &str) -> DynamicImage {
    image_reader(file, name.as_ref()).decode().unwrap()
}

/// The size and pixels of `image` as a texture gets them, by their bits, so
/// that NaN equals itself and 0 differs from -0.
fn bits(image: DynamicImage) -> (u32, u32, Vec<u32>) {
    let (width, height) = (image.width(), image.height());
    let values = image.into_rgba32f().into_raw();
    (
        width,
        height,
        values.into_iter().map(f32::to_bits).collect(),
    )
}

/// Packs `image`, which must take `pixel_size` bytes per pixel, and checks
/// that it is the same unpacked.
fn check_round_trip(image: DynamicImage, pixel_size: usize) {
    let count = (image.width() * image.height()) as usize;
    let packed = pack(image.clone(), None);
    assert_eq!(packed.len(), HEADER_SIZE + count * pixel_size);
    let unpacked = unpack(&packed).expect("it is a packed sky").unwrap();
    assert!(bits(unpacked) == bits(image), "the pixels differ");
}

#[test]
fn an_hdr_sky_keeps_every_color_and_exponent() {
    // Every exponent, zero included, with dark, uneven and bright colors.
    let pixels: Vec<_> = (0..=255u8)
        .flat_map(|exponent| {
            [
                [0, 0, 0, exponent],
                [3, 0, 1, exponent],
                [128, 7, 255, exponent],
                [255, 255, 254, exponent],
            ]
        })
        .collect();
    check_round_trip(hdr(4, &pixels), RGBE);
}

#[test]
fn an_exr_sky_keeps_values_an_hdr_cannot_hold() {
    let values = [
        0.0,
        -0.0,
        -2.5,
        0.1,
        1e30,
        f32::MAX,
        f32::MIN_POSITIVE / 4.0,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
    ];
    let value = |index: u32| values[index as usize % values.len()];
    let opaque = image::Rgb32FImage::from_fn(10, 5, |x, y| {
        image::Rgb([value(x), value(x + y), value(x + 2 * y)])
    });
    check_round_trip(exr(opaque), RGB_FLOAT);
    let transparent = Rgba32FImage::from_fn(10, 5, |x, y| {
        image::Rgba([value(x), value(x + y), 1.0, x as f32 / 9.0])
    });
    check_round_trip(exr(transparent), RGBA_FLOAT);
}

#[test]
fn one_value_an_hdr_cannot_hold_keeps_the_whole_sky_in_floats() {
    for odd in [-1.0, 1.001, f32::NAN, 256.0 * f32::exp2(120.0)] {
        let sky = image::Rgb32FImage::from_fn(4, 2, |x, y| {
            image::Rgb([if (x, y) == (3, 1) { odd } else { 1.0 }, 1.0, 0.5])
        });
        check_round_trip(exr(sky), RGB_FLOAT);
    }
    let sky = image::Rgb32FImage::from_pixel(4, 2, image::Rgb([1.0, 0.5, 0.25]));
    check_round_trip(exr(sky), RGBE);
}

fn shrunk(image: DynamicImage, width: u32) -> Rgba32FImage {
    let packed = pack(image, Some(width));
    unpack(&packed).unwrap().unwrap().into_rgba32f()
}

#[test]
fn a_shrunk_sky_averages_light_over_each_pixels_area() {
    // Light of 1 and 3 averages to 2, where averaging encoded colors would not.
    let gray = |light: f32| image::Rgb([light; 3]);
    let halved = exr(image::Rgb32FImage::from_fn(8, 4, |x, _| {
        gray(1.0 + 2.0 * (x % 2) as f32)
    }));
    let halved = shrunk(halved, 4);
    assert_eq!(halved.dimensions(), (4, 2));
    assert!(halved.pixels().all(|pixel| pixel.0 == [2.0, 2.0, 2.0, 1.0]));

    // Three pixels into two: each covers one and half of the middle one.
    let uneven = exr(image::Rgb32FImage::from_fn(3, 2, |x, _| {
        gray((x * 3) as f32)
    }));
    let uneven = shrunk(uneven, 2);
    assert_eq!(uneven.dimensions(), (2, 1));
    assert_eq!(uneven.get_pixel(0, 0).0, [1.0, 1.0, 1.0, 1.0]);
    assert_eq!(uneven.get_pixel(1, 0).0, [5.0, 5.0, 5.0, 1.0]);
}

#[test]
fn a_shrunk_panorama_still_meets_at_its_seam() {
    let light = |x: u32, y: u32| (x * 31 % 64 + y) as f32 / 8.0;
    let panorama = |turn: u32| {
        exr(image::Rgb32FImage::from_fn(64, 32, |x, y| {
            image::Rgb([light((x + turn) % 64, y), 0.1, 2.0])
        }))
    };
    // With the seam in the middle of the image, nothing at it changes.
    let (plain, turned) = (shrunk(panorama(0), 16), shrunk(panorama(32), 16));
    for (x, y, pixel) in plain.enumerate_pixels() {
        assert_eq!(pixel, turned.get_pixel((x + 8) % 16, y));
    }
}

#[test]
fn a_shrunk_hdr_sky_stays_in_shared_exponent_pixels() {
    let pixels = [
        [200, 10, 0, 130],
        [101, 11, 1, 131],
        [255, 255, 0, 120],
        [0; 4],
    ];
    let sky = hdr(4, &pixels.repeat(2));
    let exact = shrink(&sky.clone().into_rgba32f(), 2);
    let packed = pack(sky, Some(2));

    assert_eq!(packed.len(), HEADER_SIZE + 2 * RGBE);
    let packed = unpack(&packed).unwrap().unwrap().into_rgba32f();
    for (exact, packed) in exact.pixels().zip(packed.pixels()) {
        let brightest = exact.0[..3].iter().copied().fold(0.0, f32::max);
        for (exact, packed) in exact.0.iter().zip(packed.0) {
            assert!((exact - packed).abs() <= brightest / 256.0, "{packed}");
        }
    }
    // An average just below a power of two rounds up to it.
    assert_eq!(to_rgbe([0.999, 0.5, 0.0, 1.0]), [128, 64, 0, 129]);
}

#[test]
fn a_damaged_sky_gives_an_error_and_an_image_file_is_left_to_its_decoder() {
    let sky = pack(hdr(2, &[[9, 8, 7, 130]; 4]), None);
    assert!(unpack(&sky).unwrap().is_ok());
    let error = |sky: &[u8]| unpack(sky).expect("it is a packed sky").is_err();
    for length in MAGIC.len()..sky.len() {
        assert!(error(&sky[..length]), "{length} bytes");
    }
    // The width, the height and the bytes per pixel.
    for at in [8, 12, 16] {
        for number in [0, 1, 3, u32::MAX] {
            let mut damaged = sky.clone();
            damaged[at..at + 4].copy_from_slice(&number.to_le_bytes());
            assert!(error(&damaged), "{number} at {at}");
        }
    }
    assert!(unpack(b"#?RADIANCE\n").is_none());
    assert!(unpack(&[]).is_none());
}
