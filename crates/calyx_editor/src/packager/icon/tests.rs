use std::path::Path;

use image::Rgba;

use super::*;

const RED: Rgba<u8> = Rgba([255, 0, 0, 255]);

/// The images of a resource file by the sizes its group lists, each checked
/// against the PNG it names.
pub(in crate::packager) fn images(file: &[u8]) -> Vec<(u32, RgbaImage)> {
    let u16_at = |bytes: &[u8], at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let u32_at =
        |bytes: &[u8], at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let mut resources = Vec::new();
    let mut at = 0;
    while at < file.len() {
        let length = u32_at(file, at) as usize;
        let data = &file[at + 32..at + 32 + length];
        resources.push(((u16_at(file, at + 10), u16_at(file, at + 14)), data));
        at = (at + 32 + length).next_multiple_of(4);
    }
    let resource = |kind, id| {
        let found = resources.iter().find(|(key, _)| *key == (kind, id));
        found.unwrap().1
    };

    let group = resource(RT_GROUP_ICON, 1);
    assert_eq!(group.len(), 6 + 14 * usize::from(u16_at(group, 4)));
    group[6..]
        .chunks(14)
        .map(|entry| {
            let size = if entry[0] == 0 { 256 } else { entry[0].into() };
            let png = resource(RT_ICON, u16_at(entry, 12));
            assert_eq!(png.len(), u32_at(entry, 8) as usize);
            let image = image::load_from_memory_with_format(png, ImageFormat::Png).unwrap();
            assert_eq!((image.width(), image.height()), (size, size));
            (size, image.into_rgba8())
        })
        .collect()
}

fn scaled(image: RgbaImage) -> Vec<(u32, RgbaImage)> {
    images(&resource_file(image).unwrap())
}

#[test]
fn a_project_without_an_icon_gets_the_calyx_icon_at_every_size() {
    let project = Project::from_manifest(Path::new("root"), "name = \"game\"").unwrap();

    let images = images(&icon_resource(&project).unwrap());

    let sizes: Vec<u32> = images.iter().map(|(size, _)| *size).collect();
    assert_eq!(sizes, SIZES);
    // The Calyx icon is 256 px, so that size is the icon itself, apart from
    // the colours of see-through pixels.
    let icon = calyx_icon();
    let largest = &images.last().unwrap().1;
    for (packaged, original) in largest.pixels().zip(icon.rgba.chunks(4)) {
        assert_eq!(packaged[3], original[3]);
        if packaged[3] == 255 {
            assert_eq!(packaged.0, original);
        }
    }
}

#[test]
fn an_image_that_is_not_square_is_centred_on_transparency() {
    for (size, image) in scaled(RgbaImage::from_pixel(100, 50, RED)) {
        let middle = size / 2;
        assert_eq!(image[(0, middle)], RED, "{size}");
        assert_eq!(image[(size - 1, middle)], RED, "{size}");
        assert_eq!(image[(middle, 0)][3], 0, "{size}");
        assert_eq!(image[(middle, size - 1)][3], 0, "{size}");
    }
}

#[test]
fn transparent_pixels_do_not_darken_the_edges() {
    // Red on transparent black, with an edge no size lines up with.
    let image = RgbaImage::from_fn(300, 300, |x, _| if x < 145 { RED } else { Rgba([0; 4]) });

    for (size, image) in scaled(image) {
        let visible = image.pixels().filter(|pixel| pixel[3] > 0);
        assert!(visible.clone().count() > 0, "{size}");
        for pixel in visible {
            assert_eq!(pixel.0[..3], [255, 0, 0], "{size}");
        }
    }
}
