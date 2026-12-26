//! One value per pixel of an image that tiles.

use image::{Rgb, RgbImage};

/// The linear value of an sRGB channel, 0 to 1.
pub fn from_srgb(channel: u8) -> f32 {
    let value = f32::from(channel) / 255.0;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

/// The sRGB channel of a linear value, clamped to 0 to 1.
pub fn to_srgb(value: f32) -> u8 {
    let value = value.clamp(0.0, 1.0);
    let encoded = if value <= 0.0031308 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0).round() as u8
}

/// The linear luminance of `image`.
pub fn luminance(image: &RgbImage) -> Plane {
    Plane::from_image(image, |pixel| {
        0.2126 * from_srgb(pixel[0]) + 0.7152 * from_srgb(pixel[1]) + 0.0722 * from_srgb(pixel[2])
    })
}

#[derive(Clone)]
pub struct Plane {
    width: usize,
    height: usize,
    values: Vec<f32>,
}

impl Plane {
    /// The `value` of each pixel at x and y, counted from the top left.
    pub fn from_fn(width: u32, height: u32, value: impl Fn(u32, u32) -> f32) -> Self {
        Self {
            width: width as usize,
            height: height as usize,
            values: (0..height)
                .flat_map(|y| (0..width).map(move |x| (x, y)))
                .map(|(x, y)| value(x, y))
                .collect(),
        }
    }

    pub fn from_image(image: &RgbImage, value: impl Fn(Rgb<u8>) -> f32) -> Self {
        Self {
            width: image.width() as usize,
            height: image.height() as usize,
            values: image.pixels().map(|pixel| value(*pixel)).collect(),
        }
    }

    /// The value at `x`, `y`, counted from the top left. Past an edge it goes
    /// on at the opposite one.
    pub fn at(&self, x: i64, y: i64) -> f32 {
        let x = x.rem_euclid(self.width as i64) as usize;
        let y = y.rem_euclid(self.height as i64) as usize;
        self.values[y * self.width + x]
    }

    pub fn map(&self, change: impl Fn(f32) -> f32) -> Self {
        Self {
            values: self.values.iter().map(|value| change(*value)).collect(),
            ..*self
        }
    }

    pub fn zip(&self, other: &Self, combine: impl Fn(f32, f32) -> f32) -> Self {
        let pairs = self.values.iter().zip(&other.values);
        Self {
            values: pairs.map(|(a, b)| combine(*a, *b)).collect(),
            ..*self
        }
    }

    pub fn mean(&self) -> f32 {
        self.values.iter().sum::<f32>() / self.values.len() as f32
    }

    /// The values spread over 0 to 1, and the range they had. The lowest and
    /// highest 0.5 % are cut off, so that a few specks do not flatten the rest.
    pub fn stretch(&self) -> (Self, f32) {
        let mut sorted = self.values.clone();
        sorted.sort_by(f32::total_cmp);
        let cut = sorted.len() / 200;
        let (low, high) = (sorted[cut], sorted[sorted.len() - 1 - cut]);
        let range = (high - low).max(1e-6);
        (
            self.map(|value| ((value - low) / range).clamp(0.0, 1.0)),
            range,
        )
    }

    /// Averaged with a radius of about `sigma` pixels, close to a Gaussian.
    pub fn blur(&self, sigma: f32) -> Self {
        // Three box blurs of 2 r + 1 pixels have the variance r (r + 1).
        let radius = ((sigma * sigma + 0.25).sqrt() - 0.5).round().max(1.0) as usize;
        let mut plane = self.clone();
        for _ in 0..3 {
            plane = plane.box_blur_rows(radius).transposed();
            plane = plane.box_blur_rows(radius).transposed();
        }
        plane
    }

    fn box_blur_rows(&self, radius: usize) -> Self {
        let width = self.width;
        let mut values = Vec::with_capacity(self.values.len());
        for row in self.values.chunks(width) {
            let wrapped = |x: usize| f64::from(row[x % width]);
            // From `radius` left of the pixel to `radius` right of it.
            let first = width * (radius / width + 1) - radius;
            let mut sum: f64 = (first..=first + 2 * radius).map(wrapped).sum();
            for x in 0..width {
                values.push((sum / (2 * radius + 1) as f64) as f32);
                sum += wrapped(first + x + 2 * radius + 1) - wrapped(first + x);
            }
        }
        Self { values, ..*self }
    }

    fn transposed(&self) -> Self {
        let values = (0..self.width)
            .flat_map(|x| (0..self.height).map(move |y| self.values[y * self.width + x]))
            .collect();
        Self {
            width: self.height,
            height: self.width,
            values,
        }
    }
}
