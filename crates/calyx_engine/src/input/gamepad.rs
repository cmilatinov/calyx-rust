use egui::emath::remap_clamp;
use enumflags2::{bitflags, make_bitflags, BitFlags};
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
    /// Whether the button is on the directional pad.
    pub(super) fn on_dpad(self) -> bool {
        GamepadDirection::ALL
            .iter()
            .any(|direction| direction.dpad_button() == self)
    }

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

/// How far the left stick is pushed before it points in a direction.
const STICK_PUSHED: f32 = 0.5;
/// How close to its center the left stick is before it points nowhere again.
/// It is less than [`STICK_PUSHED`], so a stick held at the edge does not point
/// again and again.
const STICK_RELEASED: f32 = 0.3;

/// The buttons that use the HUD: the D-pad, A and B.
const HUD_BUTTONS: BitFlags<GamepadButton> = make_bitflags!(GamepadButton::{
    South | East | DPadUp | DPadDown | DPadLeft | DPadRight
});

/// Where the D-pad or the left stick points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GamepadDirection {
    Up,
    Down,
    Left,
    Right,
}

impl GamepadDirection {
    const ALL: [Self; 4] = [Self::Up, Self::Down, Self::Left, Self::Right];

    fn dpad_button(self) -> GamepadButton {
        match self {
            Self::Up => GamepadButton::DPadUp,
            Self::Down => GamepadButton::DPadDown,
            Self::Left => GamepadButton::DPadLeft,
            Self::Right => GamepadButton::DPadRight,
        }
    }

    /// How far the left stick is pushed this way, and how far to either side.
    fn of_left_stick(self, state: &GamepadState) -> (f32, f32) {
        let x = state.stick(GamepadStickAxis::LeftX);
        let y = state.stick(GamepadStickAxis::LeftY);
        match self {
            Self::Up => (y, x.abs()),
            Self::Down => (-y, x.abs()),
            Self::Left => (-x, y.abs()),
            Self::Right => (x, y.abs()),
        }
    }
}

/// What points in a direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DirectionSource {
    DPad,
    LeftStick,
}

/// Where the D-pad and the left stick point.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Directions {
    dpad: Option<GamepadDirection>,
    left_stick: Option<GamepadDirection>,
}

impl Directions {
    fn of(&self, source: DirectionSource) -> Option<GamepadDirection> {
        match source {
            DirectionSource::DPad => self.dpad,
            DirectionSource::LeftStick => self.left_stick,
        }
    }

    /// The directions of `state`, which came after these. A direction stays
    /// while the player holds it, so a diagonal does not switch between two.
    fn next(self, state: &GamepadState) -> Self {
        let dpad_down = |direction: &GamepadDirection| state.is_down(direction.dpad_button());
        let stick_held = |direction: &GamepadDirection| {
            let (ahead, aside) = direction.of_left_stick(state);
            ahead > STICK_RELEASED && ahead * 2.0 > aside
        };
        let stick_pushed = |direction: &GamepadDirection| {
            let (ahead, aside) = direction.of_left_stick(state);
            ahead >= STICK_PUSHED && ahead >= aside
        };
        let all = GamepadDirection::ALL.into_iter();
        Self {
            dpad: self
                .dpad
                .filter(dpad_down)
                .or_else(|| all.clone().find(dpad_down)),
            left_stick: self
                .left_stick
                .filter(stick_held)
                .or_else(|| all.clone().find(stick_pushed)),
        }
    }
}

/// This frame's gamepad state and that of the frame before it, which give a
/// button its press and release edges. A host that runs a
/// [`UiRuntime`](crate::ui::UiRuntime) itself keeps one, calls
/// [`Self::advance`] each frame, and passes it in
/// [`UiInput::gamepad`](crate::ui::UiInput::gamepad).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GamepadFrame {
    current: GamepadState,
    previous: GamepadState,
    directions: Directions,
    previous_directions: Directions,
}

impl GamepadFrame {
    /// Goes on to the next frame, in which the gamepad is in `state`.
    pub fn advance(&mut self, state: GamepadState) {
        self.previous = std::mem::replace(&mut self.current, state);
        self.previous_directions = self.directions;
        self.directions = self.directions.next(&state);
    }

    /// Where `source` points.
    pub(crate) fn direction(&self, source: DirectionSource) -> Option<GamepadDirection> {
        self.directions.of(source)
    }

    /// Where `source` points, when it did not point there in the last frame.
    pub(crate) fn pressed_direction(&self, source: DirectionSource) -> Option<GamepadDirection> {
        self.direction(source)
            .filter(|direction| self.previous_directions.of(source) != Some(*direction))
    }

    pub(super) fn is_down(&self, button: GamepadButton) -> bool {
        self.current.is_down(button)
    }

    /// Whether `button` was down in the frame before this one.
    fn was_down(&self, button: GamepadButton) -> bool {
        self.previous.is_down(button)
    }

    pub(crate) fn button(&self, button: GamepadButton) -> ActionState {
        let pressed = self.is_down(button);
        let was_pressed = self.was_down(button);
        ActionState {
            pressed,
            just_pressed: pressed && !was_pressed,
            just_released: !pressed && was_pressed,
        }
    }
}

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
        let state = &frame.current;
        let [x, y] = [GamepadStickAxis::LeftX, GamepadStickAxis::LeftY].map(|it| state.stick(it));
        let pushed = x.abs().max(y.abs()) > STICK_RELEASED;
        Self {
            buttons: self.buttons & frame.previous.down,
            left_stick: self.left_stick && pushed,
        }
    }

    /// `frame` as the game sees it, with what the HUD has at rest.
    pub(super) fn hide_from(self, mut frame: GamepadFrame) -> GamepadFrame {
        for state in [&mut frame.current, &mut frame.previous] {
            state.down.remove(self.buttons);
            if self.left_stick {
                state.set_stick(GamepadStickAxis::LeftX, 0.0);
                state.set_stick(GamepadStickAxis::LeftY, 0.0);
            }
        }
        frame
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
