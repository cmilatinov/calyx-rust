//! The `[body]` table: a person whose body TRELLIS.2 makes from a concept image.

use std::num::NonZeroU32;

use serde::Deserialize;

use crate::concept::one_line;

/// The `[body]` table of an asset file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodySettings {
    /// From the soles to the top of the head or hat, in meters.
    pub height: f64,
    /// The number of the concept image to use.
    #[serde(default = "first")]
    pub concept: NonZeroU32,
    /// The seed of the 3D generator.
    #[serde(default = "one")]
    pub seed: u32,
}

impl BodySettings {
    /// Whether its values make sense.
    pub fn check(&self) -> Result<(), &'static str> {
        if (0.3..=4.0).contains(&self.height) {
            Ok(())
        } else {
            Err("height has to be from 0.3 to 4 meters")
        }
    }
}

/// The words for the image model. The 3D generator joins fingers that touch, and an arm that
/// touches the body, so the picture keeps them apart. `look` is that of the project's vibe.
pub(crate) fn prompt(description: &str, look: Option<&str>) -> String {
    let look = look.map_or(
        "stylized realistic video game character".to_string(),
        one_line,
    );
    format!(
        "Full body character concept of a single {}, standing upright and facing the viewer \
         straight on, symmetrical A-pose, arms straight and raised sideways to 45 degrees, palms \
         facing the viewer, empty hands wide open with all five fingers straight and spread far \
         apart like a star, clear gaps between the fingers, legs slightly apart, whole body from \
         head to feet visible and centered, front view, plain light grey background, flat even \
         diffuse lighting, no shadows, no text, {look}",
        one_line(description)
    )
}

fn first() -> NonZeroU32 {
    NonZeroU32::MIN
}

fn one() -> u32 {
    1
}
