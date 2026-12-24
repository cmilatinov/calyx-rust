//! How long a change of an element's style takes, and its pace.

use crate as calyx_engine;
use crate::reflect::ReflectDefault;
use crate::utils::TypeUuid;
use calyx_engine_derive::Reflect;
use serde::{Deserialize, Serialize};

/// The pace of a change between its start and its end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "4b1f7a0d-93c5-4c0e-8e57-2d6a51f3b8c9"]
pub enum Easing {
    Linear,
    /// Starts slowly.
    EaseIn,
    /// Ends slowly.
    EaseOut,
    /// Starts and ends slowly.
    #[default]
    EaseInOut,
}

impl Easing {
    /// How much of the change shows when `time` of its duration has passed, both
    /// from 0 to 1.
    pub fn apply(self, time: f32) -> f32 {
        let time = time.clamp(0.0, 1.0);
        match self {
            Self::Linear => time,
            Self::EaseIn => time.powi(3),
            Self::EaseOut => 1.0 - (1.0 - time).powi(3),
            Self::EaseInOut => time * time * (3.0 - 2.0 * time),
        }
    }
}

/// How an element with an id changes to a style that sets this as its
/// `transition`. The runtime follows an element's style from the first frame one
/// of its styles or its look sets a transition, so set it before the change.
///
/// ```ignore
/// // Lights up at once under the pointer, and fades back in 0.3 seconds.
/// button("Play")
///     .id("play")
///     .transition(Transition::new(0.3, Easing::EaseOut))
///     .hover_style(StylePatch::default().background(GOLD).transition(Transition::NONE))
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, TypeUuid, Reflect)]
#[uuid = "c7e2d9b4-1a6f-4d38-b5f0-86e3c4a9172d"]
#[reflect(Default)]
pub struct Transition {
    /// In seconds. The change is immediate unless this is more than zero.
    pub duration: f32,
    pub easing: Easing,
}

impl Transition {
    /// An immediate change.
    pub const NONE: Self = Self::new(0.0, Easing::EaseInOut);

    pub const fn new(duration: f32, easing: Easing) -> Self {
        Self { duration, easing }
    }

    /// How much of the change shows after `elapsed` seconds, from 0 to 1, or
    /// `None` when it is over.
    pub(super) fn progress(self, elapsed: f32) -> Option<f32> {
        (elapsed < self.duration).then(|| self.easing.apply(elapsed / self.duration))
    }
}

#[cfg(test)]
mod tests;
