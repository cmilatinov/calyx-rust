//! The icon of a packaged executable, as the compiled Windows resource
//! (`.res`) the linker puts in it.
//!
//! The file is written here because it is small and the alternative, a
//! resource compiler, comes with the Windows SDK. Its layout is
//! `RESOURCEHEADER` in Microsoft's "Resource File Formats".

use std::fs;
use std::io::Cursor;

use calyx_engine::error::BoxedError;
use calyx_engine::runtime::{calyx_icon, decode_icon};
use calyx_project::Project;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, Rgba32FImage, RgbaImage};

/// The sizes Windows picks from, in pixels.
const SIZES: [u32; 6] = [16, 24, 32, 48, 64, 256];

/// Resource types of one image and of the group that lists the images.
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;

/// U.S. English, the language resource compilers use by default. An icon a
/// project's own build script embeds has it too, so the two collide in the
/// linker instead of one of them hiding the other.
const LANGUAGE: u16 = 0x0409;

/// The resource file for `project`'s window icon, or for the Calyx icon when
/// it sets none.
pub(super) fn icon_resource(project: &Project) -> Result<Vec<u8>, String> {
    let icon = match &project.window().icon {
        None => calyx_icon(),
        Some(icon) => {
            let path = project.resolve_path(icon);
            fs::read(&path)
                .map_err(BoxedError::from)
                .and_then(|bytes| decode_icon(&bytes))
                .map_err(|error| super::failed("read the window icon", &path, error))?
                .into()
        }
    };
    let image = RgbaImage::from_raw(icon.width, icon.height, icon.rgba.clone())
        .ok_or("The window icon's pixels do not match its size.")?;
    resource_file(image).map_err(|error| format!("Failed to encode the window icon: {error}"))
}

fn resource_file(image: RgbaImage) -> image::ImageResult<Vec<u8>> {
    let image = premultiplied(image);
    let mut file = Vec::new();
    // An empty resource marks the file as the 32-bit format.
    push_resource(&mut file, 0, 0, 0, &[]);

    // GRPICONDIR: reserved, type (1 is an icon), number of images.
    let mut group = Vec::new();
    push_u16s(&mut group, &[0, 1, SIZES.len() as u16]);
    for (id, size) in (1..).zip(SIZES) {
        let mut png = Cursor::new(Vec::new());
        fit(&image, size).write_to(&mut png, ImageFormat::Png)?;
        let png = png.into_inner();
        push_resource(&mut file, RT_ICON, id, LANGUAGE, &png);

        // GRPICONDIRENTRY: width and height, where 0 is 256, no palette,
        // reserved, one colour plane, bits per pixel, data length and id.
        let side = size as u8;
        group.extend([side, side, 0, 0]);
        push_u16s(&mut group, &[1, 32]);
        group.extend((png.len() as u32).to_le_bytes());
        push_u16s(&mut group, &[id]);
    }
    push_resource(&mut file, RT_GROUP_ICON, 1, LANGUAGE, &group);
    Ok(file)
}

/// `image` with its colours multiplied by alpha, so that scaling does not
/// blend the invisible colour of transparent pixels into the edges.
fn premultiplied(image: RgbaImage) -> DynamicImage {
    let mut image = DynamicImage::from(image).into_rgba32f();
    for pixel in image.pixels_mut() {
        let [red, green, blue, alpha] = pixel.0;
        pixel.0 = [red * alpha, green * alpha, blue * alpha, alpha];
    }
    image.into()
}

/// The [`premultiplied`] `image` scaled to fit a square of `size` pixels and
/// centred on transparency, with its colours restored.
fn fit(image: &DynamicImage, size: u32) -> RgbaImage {
    let scaled = image
        .resize(size, size, FilterType::Lanczos3)
        .into_rgba32f();
    let mut square = Rgba32FImage::new(size, size);
    let left = (size - scaled.width()) / 2;
    let top = (size - scaled.height()) / 2;
    image::imageops::replace(&mut square, &scaled, left.into(), top.into());
    for pixel in square.pixels_mut() {
        let [red, green, blue, alpha] = pixel.0;
        if alpha > 0.0 {
            pixel.0 = [red / alpha, green / alpha, blue / alpha, alpha];
        }
    }
    DynamicImage::from(square).into_rgba8()
}

/// Appends a resource named by number: a `RESOURCEHEADER` and `data`, padded
/// to 4 bytes.
fn push_resource(file: &mut Vec<u8>, kind: u16, id: u16, language: u16, data: &[u8]) {
    const HEADER_SIZE: u32 = 32;
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(HEADER_SIZE.to_le_bytes());
    // 0xFFFF says that a number follows, not a name.
    push_u16s(file, &[0xFFFF, kind, 0xFFFF, id]);
    // Data version, memory flags, language, version and characteristics.
    push_u16s(file, &[0, 0, 0, language, 0, 0, 0, 0]);
    file.extend(data);
    file.resize(file.len().next_multiple_of(4), 0);
}

fn push_u16s(bytes: &mut Vec<u8>, values: &[u16]) {
    bytes.extend(values.iter().flat_map(|value| value.to_le_bytes()));
}

#[cfg(test)]
pub(super) mod tests;
