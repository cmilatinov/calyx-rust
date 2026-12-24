use egui::emath::remap_clamp;
use enumflags2::{bitflags, BitFlags};
use serde::{Deserialize, Serialize};

use super::ActionState;

/// A gamepad button, named by its position on an Xbox or PlayStation pad.
#[bitflags]
#[repr(u16)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GamepadButton {
    /// The bottom face button: A on Xbox, Cross on PlayStation.
    South,
    /// The right face button: B on Xbox, Circle on PlayStation.
    East,
    /// The left face button: X on Xbox, Square on PlayStation.
    West,
    /// The top face button: Y on Xbox, Triangle on PlayStation.
    North,
    /// The left bumper.
    LeftShoulder,
    /// The right bumper.
    RightShoulder,
    /// The left trigger, down once pulled most of the way.
    LeftTrigger,
    /// The right trigger, down once pulled most of the way.
    RightTrigger,
    /// View on Xbox, Share or Create on PlayStation.
    Select,
    /// Menu on Xbox, Options on PlayStation.
    Start,
    /// Pressing the left stick in.
    LeftStick,
    /// Pressing the right stick in.
    RightStick,
    /// Up on the directional pad.
    DPadUp,
    /// Down on the directional pad.
    DPadDown,
    /// Left on the directional pad.
    DPadLeft,
    /// Right on the directional pad.
    DPadRight,
}

impl GamepadButton {
    /// Every button, in declaration order.
    pub fn all() -> impl Iterator<Item = Self> {
        BitFlags::<Self>::all().iter()
    }
}

/// One direction pair of a gamepad stick. Right and up are positive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GamepadStickAxis {
    /// The left stick, left to right.
    LeftX,
    /// The left stick, down to up.
    LeftY,
    /// The right stick, left to right.
    RightX,
    /// The right stick, down to up.
    RightY,
}

impl GamepadStickAxis {
    /// Every stick axis, in declaration order.
    pub const ALL: [Self; 4] = [Self::LeftX, Self::LeftY, Self::RightX, Self::RightY];
}

/// What the player's gamepads report for one frame. A host fills one from
/// every connected pad with a [`GamepadReader`](super::GamepadReader), and a
/// test fills one by hand. The default is a pad at rest, or no pad.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GamepadState {
    down: BitFlags<GamepadButton>,
    sticks: [f32; GamepadStickAxis::ALL.len()],
}

impl GamepadState {
    /// Presses or releases `button`.
    pub fn set_button(&mut self, button: GamepadButton, down: bool) {
        self.down.set(button, down);
    }

    /// Moves `axis` to `value`, from `-1` to `1`.
    pub fn set_stick(&mut self, axis: GamepadStickAxis, value: f32) {
        self.sticks[axis as usize] = value.clamp(-1.0, 1.0);
    }

    /// Whether `button` is down.
    pub fn is_down(&self, button: GamepadButton) -> bool {
        self.down.contains(button)
    }

    /// Where `axis` is, from `-1` to `1`, with no dead zone applied.
    pub fn stick(&self, axis: GamepadStickAxis) -> f32 {
        self.sticks[axis as usize]
    }
}

/// This frame's gamepad state and the buttons that were down in the frame
/// before it, which give a button its press and release edges.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct GamepadFrame {
    current: GamepadState,
    was_down: BitFlags<GamepadButton>,
}

impl GamepadFrame {
    pub(super) fn advance(&mut self, state: GamepadState) {
        self.was_down = self.current.down;
        self.current = state;
    }

    /// The same frame, as if nobody touched `button`.
    pub(super) fn without(mut self, button: GamepadButton) -> Self {
        self.current.set_button(button, false);
        self.was_down.remove(button);
        self
    }

    pub(super) fn is_down(&self, button: GamepadButton) -> bool {
        self.current.is_down(button)
    }

    /// Whether `button` was down in the frame before this one.
    pub(super) fn was_down(&self, button: GamepadButton) -> bool {
        self.was_down.contains(button)
    }

    pub(super) fn button(&self, button: GamepadButton) -> ActionState {
        let pressed = self.is_down(button);
        let was_pressed = self.was_down(button);
        ActionState {
            pressed,
            just_pressed: pressed && !was_pressed,
            just_released: !pressed && was_pressed,
        }
    }
}

/// A gamepad source of an axis, added to the axis's other sources.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum GamepadAxisBinding {
    /// A stick, whose value the axis takes.
    Stick {
        /// Which stick, and which way.
        axis: GamepadStickAxis,
        /// How far from its center the stick reads as `0`, from `0` to `1`.
        /// The travel past it covers the whole range, so the axis starts at
        /// `0` there and still reaches `1`.
        #[serde(default = "default_dead_zone")]
        dead_zone: f32,
    },
    /// Two buttons, such as opposite sides of the directional pad.
    Buttons {
        /// Button that contributes `+1`.
        positive: GamepadButton,
        /// Button that contributes `-1`.
        negative: GamepadButton,
    },
}

/// The dead zone of a stick binding that names none.
pub const DEFAULT_DEAD_ZONE: f32 = 0.15;

fn default_dead_zone() -> f32 {
    DEFAULT_DEAD_ZONE
}

impl GamepadAxisBinding {
    /// Binds a stick with the [`DEFAULT_DEAD_ZONE`].
    pub fn stick(axis: GamepadStickAxis) -> Self {
        Self::Stick {
            axis,
            dead_zone: DEFAULT_DEAD_ZONE,
        }
    }

    pub(super) fn value(&self, gamepad: &GamepadFrame) -> f32 {
        match *self {
            Self::Stick { axis, dead_zone } => {
                let value = gamepad.current.stick(axis);
                let dead_zone = dead_zone.max(0.0);
                if value.abs() <= dead_zone {
                    return 0.0;
                }
                remap_clamp(value.abs(), dead_zone..=1.0, 0.0..=1.0).copysign(value)
            }
            Self::Buttons { positive, negative } => {
                gamepad.is_down(positive) as u8 as f32 - gamepad.is_down(negative) as u8 as f32
            }
        }
    }
}
