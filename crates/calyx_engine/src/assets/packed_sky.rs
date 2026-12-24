//! A sky's pixels as a `.cxassets` file stores them, arranged so that they
//! compress better than in their `.hdr` or `.exr` file and load faster.
//! `docs/design/assets/asset-files.md` describes the format.

use image::{DynamicImage, Rgba32FImage};

use crate::error::BoxedError;

/// The first bytes of a packed sky, which no image file starts with.
const MAGIC: [u8; 8] = *b"CXPANORA";
/// The magic, the width, the height and the bytes per pixel.
const HEADER_SIZE: usize = 8 + 4 + 4 + 4;

/// Bytes per pixel of the three ways to store pixels, which name them in the
/// header: shared-exponent bytes as in an `.hdr` file, and 32-bit floats
/// without and with alpha.
const RGBE: usize = 4;
const RGB_FLOAT: usize = 12;
const RGBA_FLOAT: usize = 16;

/// The pixels of `image`, first shrunk to `width` when one is given. They are
/// stored in the smallest way that holds all of them exactly. A shrunk image
/// is stored in the way its original would be, so averages of shared-exponent
/// pixels are rounded to such pixels.
pub(super) fn pack(image: DynamicImage, width: Option<u32>) -> Vec<u8> {
    let mut image = image.into_rgba32f();
    let scales = rgbe_scales();
    let bits = |pixel: [f32; 4]| pixel.map(f32::to_bits);
    let is_rgbe = image
        .pixels()
        .all(|pixel| bits(from_rgbe(to_rgbe(pixel.0), &scales)) == bits(pixel.0));
    if let Some(width) = width {
        image = shrink(&image, width);
    }
    let opaque = image.pixels().all(|pixel| pixel.0[3] == 1.0);

    if is_rgbe {
        store(&image, to_rgbe)
    } else if opaque {
        store::<RGB_FLOAT>(&image, |[r, g, b, _]| bytemuck::cast([r, g, b]))
    } else {
        store::<RGBA_FLOAT>(&image, bytemuck::cast)
    }
}

/// The image [`pack`] stored in `bytes`, or `None` when they are anything
/// else, such as an image file.
pub(super) fn unpack(bytes: &[u8]) -> Option<Result<DynamicImage, BoxedError>> {
    bytes.starts_with(&MAGIC).then(|| {
        let image = unpack_pixels(bytes).ok_or("the packed sky is damaged")?;
        Ok(DynamicImage::ImageRgba32F(image))
    })
}

fn unpack_pixels(bytes: &[u8]) -> Option<Rgba32FImage> {
    let (header, content) = bytes.split_at_checked(HEADER_SIZE)?;
    let number = |at: usize| Some(u32::from_le_bytes(header[at..at + 4].try_into().ok()?));
    let (width, height, pixel_size) = (number(8)?, number(12)?, number(16)? as usize);
    let count = (width as usize).checked_mul(height as usize)?;
    if count == 0 || count.checked_mul(pixel_size)? != content.len() {
        return None;
    }

    let pixels: Vec<f32> = match pixel_size {
        RGBE => {
            let scales = rgbe_scales();
            load(content, |pixel| from_rgbe(pixel, &scales))
        }
        RGB_FLOAT => load::<RGB_FLOAT>(content, |pixel| {
            let [r, g, b]: [f32; 3] = bytemuck::cast(pixel);
            [r, g, b, 1.0]
        }),
        RGBA_FLOAT => load::<RGBA_FLOAT>(content, bytemuck::cast),
        _ => return None,
    };
    Rgba32FImage::from_raw(width, height, pixels)
}

/// The header, then the first byte of every pixel, the second of every pixel
/// and so on, each as its difference from the one before it. `to_bytes` gives
/// a pixel's bytes.
fn store<const N: usize>(image: &Rgba32FImage, to_bytes: impl Fn([f32; 4]) -> [u8; N]) -> Vec<u8> {
    let count = image.pixels().len();
    let mut bytes = Vec::with_capacity(HEADER_SIZE + count * N);
    bytes.extend(MAGIC);
    for number in [image.width(), image.height(), N as u32] {
        bytes.extend(number.to_le_bytes());
    }
    bytes.resize(HEADER_SIZE + count * N, 0);
    let content = &mut bytes[HEADER_SIZE..];
    let mut previous = [0; N];
    for (index, pixel) in image.pixels().enumerate() {
        let pixel = to_bytes(pixel.0);
        for plane in 0..N {
            content[plane * count + index] = pixel[plane].wrapping_sub(previous[plane]);
        }
        previous = pixel;
    }
    bytes
}

/// The pixels [`store`] wrote after its header, as the floats `from_bytes`
/// makes of their bytes.
fn load<const N: usize>(content: &[u8], from_bytes: impl Fn([u8; N]) -> [f32; 4]) -> Vec<f32> {
    let count = content.len() / N;
    let planes: [&[u8]; N] = std::array::from_fn(|plane| &content[plane * count..][..count]);
    let mut pixels = Vec::with_capacity(count * 4);
    let mut pixel = [0u8; N];
    for index in 0..count {
        for (byte, plane) in pixel.iter_mut().zip(&planes) {
            *byte = byte.wrapping_add(plane[index]);
        }
        pixels.extend(from_bytes(pixel));
    }
    pixels
}

/// What an `.hdr` file multiplies a pixel's three color bytes by, for each
/// value of its fourth, the exponent.
fn rgbe_scales() -> [f32; 256] {
    std::array::from_fn(|exponent| match exponent {
        0 => 0.0,
        _ => f32::exp2(exponent as f32 - 136.0),
    })
}

fn from_rgbe([r, g, b, exponent]: [u8; 4], scales: &[f32; 256]) -> [f32; 4] {
    let scale = scales[exponent as usize];
    [r as f32 * scale, g as f32 * scale, b as f32 * scale, 1.0]
}

/// The nearest shared-exponent pixel, which drops alpha and cannot hold
/// negative or very bright colors.
fn to_rgbe([r, g, b, _]: [f32; 4]) -> [u8; 4] {
    // As `f64`, in which no `f32` is subnormal.
    let brightest = f64::from(r.max(g).max(b));
    if brightest == 0.0 {
        return [0; 4];
    }
    // The exponent that puts the brightest color between 128 and 256.
    let mut exponent = ((brightest.to_bits() >> 52) as i32 - 1023 + 129).clamp(1, 255);
    let scale = |exponent: i32| f64::from(136 - exponent).exp2();
    if exponent < 255 && (brightest * scale(exponent)).round() == 256.0 {
        exponent += 1;
    }
    let [r, g, b] = [r, g, b].map(|color| (f64::from(color) * scale(exponent)).round() as u8);
    [r, g, b, exponent as u8]
}

/// `image` scaled down to `width`, keeping its proportions. Each pixel is the
/// average of the area it covers, in linear light as the colors are stored. No
/// area reaches over an edge, so a panorama's left and right edges still meet.
fn shrink(image: &Rgba32FImage, width: u32) -> Rgba32FImage {
    let (from_width, from_height) = image.dimensions();
    let height = (f64::from(from_height) * f64::from(width) / f64::from(from_width)).round();
    let height = (height as u32).max(1);
    let columns: Vec<_> = (0..width).map(|x| covered(x, from_width, width)).collect();
    let area = f64::from(from_width) * f64::from(from_height);

    let mut shrunk = Rgba32FImage::new(width, height);
    for (y, pixels) in shrunk.enumerate_rows_mut() {
        let mut sums = vec![[0.0; 4]; width as usize];
        for (row, row_weight) in covered(y, from_height, height) {
            for (sum, columns) in sums.iter_mut().zip(&columns) {
                for &(column, weight) in columns {
                    let pixel = image.get_pixel(column, row).0;
                    for (sum, value) in sum.iter_mut().zip(pixel) {
                        *sum += f64::from(value) * weight * row_weight;
                    }
                }
            }
        }
        for ((_, _, pixel), sum) in pixels.zip(sums) {
            pixel.0 = sum.map(|sum| (sum / area) as f32);
        }
    }
    shrunk
}

/// The pixels of a line of `from` that pixel `index` covers once the line is
/// scaled down to `to`, each with how much of it is covered. The amounts are
/// whole numbers that add up to `from`.
fn covered(index: u32, from: u32, to: u32) -> Vec<(u32, f64)> {
    let (index, from, to) = (u64::from(index), u64::from(from), u64::from(to));
    let (start, end) = (index * from, (index + 1) * from);
    (start / to..end.div_ceil(to))
        .map(|pixel| {
            let overlap = end.min((pixel + 1) * to) - start.max(pixel * to);
            (pixel as u32, overlap as f64)
        })
        .collect()
}

#[cfg(test)]
mod tests;
