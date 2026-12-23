use gilrs::ev::filter::axis_dpad_to_button;
use gilrs::{Axis, Button, EventType, Filter, Gilrs, GilrsBuilder};

use super::{GamepadButton, GamepadState, GamepadStickAxis};

/// Reads the connected gamepads for a host, the player or the editor. Every
/// pad controls the one local player, so their states are merged.
pub struct GamepadReader {
    /// `None` when the platform's gamepad support did not start.
    gilrs: Option<Gilrs>,
}

impl GamepadReader {
    /// Starts reading gamepads. A failure is logged, and the reader then
    /// reports no pad.
    pub fn new() -> Self {
        // The filters gilrs applies by default include a dead zone, and the
        // action map applies its own. `read` runs the one filter it needs,
        // and then has to update the state itself.
        let gilrs = GilrsBuilder::new()
            .with_default_filters(false)
            .set_update_state(false)
            .with_force_feedback(false)
            .build();
        match gilrs {
            Ok(gilrs) => {
                log::info!("Reading gamepads, {} connected", gilrs.gamepads().count());
                Self { gilrs: Some(gilrs) }
            }
            Err(error) => {
                log::warn!("Failed to start reading gamepads: {error}");
                Self { gilrs: None }
            }
        }
    }

    /// The state of every connected pad for this frame, pads connected since
    /// the last call included. A button pressed and released between two
    /// calls is down for one of them. Where two pads move the same stick, the
    /// one further from its center counts.
    pub fn read(&mut self) -> GamepadState {
        let mut state = GamepadState::default();
        let Some(gilrs) = &mut self.gilrs else {
            return state;
        };
        while let Some(event) = gilrs.next_event().filter_ev(&axis_dpad_to_button, gilrs) {
            gilrs.update(&event);
            match event.event {
                EventType::ButtonPressed(pressed, _) => {
                    if let Some(button) =
                        GamepadButton::all().find(|button| gilrs_button(*button) == pressed)
                    {
                        state.set_button(button, true);
                    }
                }
                EventType::Connected => {
                    log::info!("Gamepad connected: {}", gilrs.gamepad(event.id).name());
                }
                EventType::Disconnected => {
                    log::info!("Gamepad disconnected: {}", gilrs.gamepad(event.id).name());
                }
                _ => {}
            }
        }
        for (_, gamepad) in gilrs.gamepads() {
            for button in GamepadButton::all() {
                if gamepad.is_pressed(gilrs_button(button)) {
                    state.set_button(button, true);
                }
            }
            for axis in GamepadStickAxis::ALL {
                let value = gamepad.value(gilrs_axis(axis));
                if value.abs() > state.stick(axis).abs() {
                    state.set_stick(axis, value);
                }
            }
        }
        state
    }
}

impl Default for GamepadReader {
    fn default() -> Self {
        Self::new()
    }
}

fn gilrs_button(button: GamepadButton) -> Button {
    match button {
        GamepadButton::South => Button::South,
        GamepadButton::East => Button::East,
        GamepadButton::West => Button::West,
        GamepadButton::North => Button::North,
        GamepadButton::LeftShoulder => Button::LeftTrigger,
        GamepadButton::RightShoulder => Button::RightTrigger,
        GamepadButton::LeftTrigger => Button::LeftTrigger2,
        GamepadButton::RightTrigger => Button::RightTrigger2,
        GamepadButton::Select => Button::Select,
        GamepadButton::Start => Button::Start,
        GamepadButton::LeftStick => Button::LeftThumb,
        GamepadButton::RightStick => Button::RightThumb,
        GamepadButton::DPadUp => Button::DPadUp,
        GamepadButton::DPadDown => Button::DPadDown,
        GamepadButton::DPadLeft => Button::DPadLeft,
        GamepadButton::DPadRight => Button::DPadRight,
    }
}

fn gilrs_axis(axis: GamepadStickAxis) -> Axis {
    match axis {
        GamepadStickAxis::LeftX => Axis::LeftStickX,
        GamepadStickAxis::LeftY => Axis::LeftStickY,
        GamepadStickAxis::RightX => Axis::RightStickX,
        GamepadStickAxis::RightY => Axis::RightStickY,
    }
}
