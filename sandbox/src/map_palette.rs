//! The tank game's map palettes, as `docs/design/art/tank-game-direction.md`
//! lists them. Model generation writes a material set per palette, and a
//! scene's `ComponentCombatPalette` picks the one its combat signals use.

use calyx_engine::reflect::Reflect;
use calyx_engine::utils::TypeUuid;
use serde::{Deserialize, Serialize};

/// One of the direction's map palettes.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, TypeUuid, Serialize, Deserialize, Reflect,
)]
#[uuid = "d79f7d60-f39b-47a5-9f6a-501f6605e78a"]
pub enum MapPalette {
    /// Sunny Battlefield.
    #[default]
    Sunny,
    Sunbaked,
    Moonlit,
}

impl MapPalette {
    pub const ALL: [MapPalette; 3] = [MapPalette::Sunny, MapPalette::Sunbaked, MapPalette::Moonlit];

    /// The folder the palette's generated materials and prefabs go in.
    pub fn folder(self) -> &'static str {
        match self {
            MapPalette::Sunny => "sunny",
            MapPalette::Sunbaked => "sunbaked",
            MapPalette::Moonlit => "moonlit",
        }
    }
}
