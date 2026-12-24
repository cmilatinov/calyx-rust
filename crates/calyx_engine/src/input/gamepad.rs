use calyx_ui::gamepad::{GamepadButton, GamepadFrame, GamepadStickAxis, STICK_RELEASED};
use egui::emath::remap_clamp;
use enumflags2::{make_bitflags, BitFlags};
use serde::{Deserialize, Serialize};

/// The buttons that use the HUD: the D-pad, A and B.
const HUD_BUTTONS: BitFlags<GamepadButton> = make_bitflags!(GamepadButton::{
    South | East | DPadUp | DPadDown | DPadLeft | DPadRight
});

/// The gamepad inputs the HUD has and the game does not.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct HudGamepad {
    buttons: BitFlags<GamepadButton>,
    left_stick: bool,
}

impl HudGamepad {
    /// What the HUD has in `frame`. While it `uses` the gamepad that is
    /// everything it can use, and afterwards what the player has not let go of
    /// since. The release of a button is still the HUD's.
    pub(super) fn next(self, uses: bool, frame: &GamepadFrame) -> Self {
        if uses {
            return Self {
                buttons: HUD_BUTTONS,
                left_stick: true,
            };
        }
        let state = frame.current();
        let [x, y] = [GamepadStickAxis::LeftX, GamepadStickAxis::LeftY].map(|it| state.stick(it));
        let pushed = x.abs().max(y.abs()) > STICK_RELEASED;
        let held = |button: &GamepadButton| frame.previous().is_down(*button);
        Self {
            buttons: self.buttons.iter().filter(held).collect(),
            left_stick: self.left_stick && pushed,
        }
    }

    /// `frame` as the game sees it, with what the HUD has at rest.
    pub(super) fn hide_from(self, frame: GamepadFrame) -> GamepadFrame {
        let mut hidden = GamepadFrame::default();
        for mut state in [*frame.previous(), *frame.current()] {
            for button in self.buttons {
                state.set_button(button, false);
            }
            if self.left_stick {
                state.set_stick(GamepadStickAxis::LeftX, 0.0);
                state.set_stick(GamepadStickAxis::LeftY, 0.0);
            }
            hidden.advance(state);
        }
        hidden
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
                let value = gamepad.current().stick(axis);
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
