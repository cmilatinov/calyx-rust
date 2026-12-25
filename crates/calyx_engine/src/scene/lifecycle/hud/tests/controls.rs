//! Checkboxes, radio buttons and sliders whose values a component holds.

use super::*;
use crate::input::{GamepadAxisBinding, GamepadButton, GamepadStickAxis};
use crate::scene::GameObject;
use crate::ui::{checkbox, radio_button, Slider};

/// A slider this wide moves its thumb over 200 points.
const SLIDER_WIDTH: f32 = 219.2;
const ROW_HEIGHT: f32 = 40.0;
const VSYNC: f32 = 0.0;
const LOW: f32 = 1.0;
const HIGH: f32 = 2.0;
const VOLUME: f32 = 3.0;
const ZOOM: f32 = 4.0;

/// The settings of a game, one control under the other, how often its own
/// binding on Right acted, and how far its axis on the left stick moved.
#[component(uuid = "c1f5a0d7-94b3-4e62-8d1f-6a7e30b9c254", hooks(Update, Hud))]
#[derive(Default, Clone, Debug, PartialEq)]
struct TestHudSettings {
    disabled: bool,
    vsync: bool,
    high_quality: bool,
    volume: f32,
    zoom: f32,
    turns: u32,
    /// How often its binding on A began or ended.
    shots: u32,
    moved: f32,
}

impl ComponentUpdate for TestHudSettings {
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        _resources: &mut Resources,
        input: &Input,
    ) {
        this.write(ctx.scene, |settings| {
            settings.vsync ^= input.hud_clicked("vsync");
            if input.hud_clicked("low") {
                settings.high_quality = false;
            }
            if input.hud_clicked("high") {
                settings.high_quality = true;
            }
            if let Some(volume) = input.hud_slider("volume") {
                settings.volume = volume;
            }
            if let Some(zoom) = input.hud_slider("zoom") {
                settings.zoom = zoom;
            }
            settings.turns += input.action("turn").just_pressed() as u32;
            let shoot = input.action("shoot");
            settings.shots += (shoot.just_pressed() || shoot.just_released()) as u32;
            settings.moved += input.axis("move").abs();
        });
    }
}

impl ComponentHud for TestHudSettings {
    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        _ui: &UiContext,
        _viewport: UiRect,
    ) -> Option<Element> {
        let settings = this.read(ctx.scene, |settings| settings.clone())?;
        let slider = |slider: Slider| slider.build().width(UiLength::Px(SLIDER_WIDTH));
        let controls = [
            checkbox("V-sync", settings.vsync).id("vsync"),
            radio_button("Low", !settings.high_quality).id("low"),
            radio_button("High", settings.high_quality).id("high"),
            slider(Slider::new("volume", settings.volume, 0.0..=100.0).step(30.0)),
            slider(Slider::new("zoom", settings.zoom, 1.0..=3.0)),
        ];
        Some(column().children(controls.map(|control| {
            control
                .height(UiLength::Px(ROW_HEIGHT))
                .disabled(settings.disabled)
        })))
    }
}

struct Settings {
    runner: HeadlessSceneRunner,
    object: GameObject,
}

impl Settings {
    fn new(disabled: bool) -> Self {
        let mut builder = SceneBuilder::new(crate::test_support::test_registries());
        let object = builder.spawn("settings");
        builder.add_component(
            object,
            TestHudSettings {
                disabled,
                zoom: 2.0,
                ..Default::default()
            },
        );
        let mut runner = HeadlessSceneRunner::from_scene(builder.finish());
        let mut map = ActionMap::new();
        map.bind_action("turn", InputBinding::Key(egui::Key::ArrowRight));
        map.bind_action("shoot", InputBinding::GamepadButton(GamepadButton::South));
        map.bind_gamepad_axis("move", GamepadAxisBinding::stick(GamepadStickAxis::LeftY));
        runner.resources_mut().input.set_action_map(map);
        Self { runner, object }
    }

    fn values(&self) -> TestHudSettings {
        let values = self.runner.scene();
        values
            .read_component(self.object, |settings: &TestHudSettings| settings.clone())
            .unwrap()
    }

    /// Moves the pointer to `x` in the control `row`, pressed or not, and runs
    /// the update that reads what it did.
    fn point(&mut self, x: f32, row: f32, pressed: bool) {
        let position = egui::pos2(x, (row + 0.5) * ROW_HEIGHT);
        self.runner.move_pointer(position);
        self.runner.enqueue_event(egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        self.runner.step();
        self.runner.step();
    }

    fn click(&mut self, x: f32, row: f32) {
        self.point(x, row, true);
        self.point(x, row, false);
    }

    fn tap_pad(&mut self, button: GamepadButton) {
        for down in [true, false] {
            self.runner.gamepad_mut().set_button(button, down);
            self.runner.step();
        }
        self.runner.step();
    }

    fn push_stick(&mut self, y: f32) {
        let gamepad = self.runner.gamepad_mut();
        gamepad.set_stick(GamepadStickAxis::LeftY, y);
        self.runner.step();
    }

    fn tap(&mut self, key: egui::Key) {
        self.runner.press_key(key);
        self.runner.step();
        self.runner.release_key(key);
        self.runner.step();
    }
}

/// Where the middle of the thumb is at `fraction` of its way.
fn x_at(fraction: f32) -> f32 {
    9.6 + 200.0 * fraction
}

#[test]
fn an_update_hook_changes_values_when_a_box_or_its_label_is_clicked() {
    let mut settings = Settings::new(false);
    let (on_box, on_label) = (5.0, 40.0);
    settings.click(on_box, VSYNC);
    assert!(settings.values().vsync);
    settings.click(on_label, VSYNC);
    assert!(!settings.values().vsync);

    for x in [on_box, on_label] {
        settings.click(x, HIGH);
        assert!(settings.values().high_quality);
        // The chosen one stays chosen.
        settings.click(x, HIGH);
        assert!(settings.values().high_quality);
        settings.click(x, LOW);
        assert!(!settings.values().high_quality);
    }
}

#[test]
fn an_update_hook_stores_what_a_slider_is_dragged_to() {
    let mut settings = Settings::new(false);
    settings.point(x_at(0.62), VOLUME, true);
    assert_eq!(settings.values().volume, 60.0);
    settings.point(x_at(0.93), ZOOM, true);
    assert_eq!(settings.values().volume, 90.0);
    settings.point(900.0, 10.0, true);
    assert_eq!(settings.values().volume, 100.0);
    settings.point(x_at(0.33), VOLUME, false);
    assert_eq!(settings.values().volume, 30.0);
    assert_eq!(settings.values().zoom, 2.0);

    settings.point(x_at(0.75), ZOOM, true);
    assert!((settings.values().zoom - 2.5).abs() < 0.01);
    settings.point(-20.0, ZOOM, false);
    assert_eq!(settings.values().zoom, 1.0);
}

#[test]
fn the_keyboard_uses_every_control_and_a_slider_keeps_right_from_the_game() {
    let mut settings = Settings::new(false);
    settings.tap(egui::Key::ArrowRight);
    assert_eq!(settings.values().turns, 1);

    settings.tap(egui::Key::Tab);
    settings.tap(egui::Key::Space);
    assert!(settings.values().vsync);
    for _ in 0..2 {
        settings.tap(egui::Key::Tab);
    }
    settings.tap(egui::Key::Enter);
    assert!(settings.values().high_quality);
    // No slider has focus yet.
    settings.tap(egui::Key::ArrowRight);
    assert_eq!(
        (settings.values().turns, settings.values().volume),
        (2, 0.0)
    );

    settings.tap(egui::Key::Tab);
    for volume in [30.0, 60.0, 90.0, 100.0, 100.0] {
        settings.tap(egui::Key::ArrowRight);
        assert_eq!(settings.values().volume, volume);
    }
    for volume in [90.0, 60.0, 30.0, 0.0, 0.0] {
        settings.tap(egui::Key::ArrowLeft);
        assert_eq!(settings.values().volume, volume);
    }
    settings.tap(egui::Key::Tab);
    settings.tap(egui::Key::ArrowRight);
    assert!((settings.values().zoom - 2.1).abs() < 0.001);
    assert_eq!(settings.values().turns, 2);

    settings.tap(egui::Key::Escape);
    settings.tap(egui::Key::ArrowRight);
    assert_eq!(settings.values().turns, 3);
}

#[test]
fn a_gamepad_uses_every_control_and_the_game_gets_it_back_once_let_go() {
    use GamepadButton::{DPadDown, DPadRight, East, South};
    let mut settings = Settings::new(false);
    settings.tap_pad(South);
    settings.push_stick(1.0);
    settings.push_stick(0.0);
    assert_eq!((settings.values().shots, settings.values().moved), (2, 1.0));

    // The game does not bind the D-pad, which gives focus to the first control.
    settings.tap_pad(DPadDown);
    settings.tap_pad(South);
    assert!(settings.values().vsync);
    settings.push_stick(-1.0);
    settings.push_stick(0.0);
    settings.tap_pad(DPadDown);
    settings.tap_pad(South);
    assert!(settings.values().high_quality);
    settings.tap_pad(DPadDown);
    for volume in [30.0, 60.0, 90.0, 100.0] {
        settings.tap_pad(DPadRight);
        assert_eq!(settings.values().volume, volume);
    }

    // B releases focus while the player still holds the stick and A.
    let gamepad = settings.runner.gamepad_mut();
    gamepad.set_button(South, true);
    gamepad.set_stick(GamepadStickAxis::LeftY, 1.0);
    settings.runner.step();
    settings.tap_pad(East);
    settings.runner.step_many(5);
    settings.runner.gamepad_mut().set_button(South, false);
    settings.push_stick(0.0);
    assert_eq!((settings.values().shots, settings.values().moved), (2, 1.0));
    settings.tap_pad(South);
    settings.push_stick(1.0);
    assert_eq!((settings.values().shots, settings.values().moved), (4, 2.0));
}

#[test]
fn disabled_controls_change_nothing_and_leave_the_game_its_keys() {
    let mut settings = Settings::new(true);
    let before = settings.values();
    for row in [VSYNC, LOW, HIGH] {
        settings.click(5.0, row);
        settings.click(40.0, row);
    }
    for row in [VOLUME, ZOOM] {
        settings.point(x_at(0.8), row, true);
        settings.point(x_at(0.2), row, false);
    }
    for key in [egui::Key::Tab, egui::Key::Space, egui::Key::Enter] {
        settings.tap(key);
    }
    assert_eq!(settings.values(), before);
    settings.tap(egui::Key::ArrowRight);
    assert_eq!(settings.values().turns, 1);
}
