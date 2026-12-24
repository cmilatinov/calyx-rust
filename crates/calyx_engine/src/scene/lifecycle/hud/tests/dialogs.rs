//! A dialog and a tooltip of one component over the HUD of another.

use super::*;
use crate::input::{GamepadAxisBinding, GamepadButton};
use crate::scene::GameObject;
use crate::ui::{Dialog, FocusRequest, UiFrame};

/// A pause dialog that its own action opens, and how often the game got the
/// inputs a dialog keeps.
#[component(uuid = "0a7d3c51-48be-4f19-9e62-b5c8d1f0a274", hooks(Update, Hud))]
#[derive(Default, Clone, Copy, Debug, PartialEq)]
struct TestHudPause {
    open: bool,
    fixed: bool,
    opened: u32,
    resumed: u32,
    jumps: u32,
    landings: u32,
    /// How far an axis on B and X moved, in all.
    lift: f32,
}

impl ComponentUpdate for TestHudPause {
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        _resources: &mut Resources,
        input: &Input,
    ) {
        this.write(ctx.scene, |pause| {
            if input.action("pause").just_pressed() {
                pause.open = true;
                pause.opened += 1;
            }
            if input.hud_close_requested("pause") {
                pause.open = false;
            }
            pause.resumed += input.hud_clicked("resume") as u32;
            let jump = input.action("jump");
            pause.jumps += jump.just_pressed() as u32;
            pause.landings += jump.just_released() as u32;
            pause.lift += input.axis("lift");
        });
    }
}

impl ComponentHud for TestHudPause {
    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        _ui: &UiContext,
        _viewport: UiRect,
    ) -> Option<Element> {
        let pause = this.read(ctx.scene, |pause| *pause)?;
        let resume = button("resume").id("resume").tooltip(text("resume tip"));
        pause.open.then(|| {
            Dialog::new("pause")
                .closable(!pause.fixed)
                .build()
                .child(resume)
        })
    }
}

/// A button over the whole view, whose component comes after the pause dialog's.
#[component(uuid = "f3e19b60-7d24-4c85-a1fb-92c60e8d5b17", hooks(Update, Hud))]
#[derive(Default, Clone, Copy)]
struct TestHudCover {
    clicks: u32,
}

impl ComponentUpdate for TestHudCover {
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        _resources: &mut Resources,
        input: &Input,
    ) {
        let clicks = input.hud_clicked("cover") as u32;
        this.write(ctx.scene, |cover| cover.clicks += clicks);
    }
}

impl ComponentHud for TestHudCover {
    fn build_hud(
        _this: HookTarget<Self>,
        _ctx: ComponentReadContext,
        _ui: &UiContext,
        _viewport: UiRect,
    ) -> Option<Element> {
        let cover = button("cover").id("cover");
        Some(cover.width(UiLength::Fill).height(UiLength::Fill))
    }
}

struct Paused {
    runner: HeadlessSceneRunner,
    pause: GameObject,
    cover: GameObject,
}

impl Paused {
    fn new(pause: TestHudPause) -> Self {
        let mut builder = SceneBuilder::new(crate::test_support::test_registries());
        let (pause_object, cover) = (builder.spawn("pause"), builder.spawn("cover"));
        builder.add_component(pause_object, pause);
        builder.add_component(cover, TestHudCover::default());
        let mut runner = HeadlessSceneRunner::from_scene(builder.finish());
        let mut map = ActionMap::new();
        map.bind_action("pause", InputBinding::Key(egui::Key::Escape));
        map.bind_action("jump", InputBinding::Key(egui::Key::Space));
        map.bind_action("jump", InputBinding::GamepadButton(GamepadButton::East));
        let lift = GamepadAxisBinding::Buttons {
            positive: GamepadButton::East,
            negative: GamepadButton::West,
        };
        map.bind_gamepad_axis("lift", lift);
        runner.resources_mut().input.set_action_map(map);
        Self {
            runner,
            pause: pause_object,
            cover,
        }
    }

    fn pause(&self) -> TestHudPause {
        let scene = self.runner.scene();
        scene
            .read_component(self.pause, |pause: &TestHudPause| *pause)
            .unwrap()
    }

    fn cover_clicks(&self) -> u32 {
        let scene = self.runner.scene();
        scene
            .read_component(self.cover, |cover: &TestHudCover| cover.clicks)
            .unwrap()
    }

    fn tap(&mut self, key: egui::Key) {
        self.runner.press_key(key);
        self.runner.step();
        self.runner.release_key(key);
        self.runner.step();
    }

    fn tap_back(&mut self) {
        for down in [true, true, true, false] {
            let gamepad = self.runner.gamepad_mut();
            gamepad.set_button(GamepadButton::East, down);
            self.runner.step();
        }
    }

    /// How often the game's own action on B began and ended, and how far its
    /// axis on B moved.
    fn back(&self) -> (u32, u32, f32) {
        let pause = self.pause();
        (pause.jumps, pause.landings, pause.lift)
    }

    fn click(&mut self, position: egui::Pos2) {
        self.runner.move_pointer(position);
        for pressed in [true, false] {
            self.runner.enqueue_event(egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            self.runner.step();
        }
        self.runner.step();
    }
}

#[test]
fn the_key_that_opens_a_dialog_does_not_close_it_and_the_next_press_does() {
    let mut game = Paused::new(TestHudPause::default());
    game.tap(egui::Key::Escape);
    assert!(game.pause().open);
    game.tap(egui::Key::Escape);
    // The game's own binding on Escape did not open it again.
    assert!(!game.pause().open);
    assert_eq!(game.pause().opened, 1);
    game.tap(egui::Key::Escape);
    assert_eq!((game.pause().open, game.pause().opened), (true, 2));
}

#[test]
fn a_dialog_that_is_the_whole_hud_opens_anew_each_time() {
    let mut game = Paused::new(TestHudPause::default());
    let cover = game.cover;
    game.runner.scene_mut().delete(cover);
    for opened in 1..=2 {
        game.tap(egui::Key::Escape);
        assert_eq!((game.pause().open, game.pause().opened), (true, opened));
        game.tap(egui::Key::Escape);
        assert_eq!((game.pause().open, game.pause().opened), (false, opened));
    }
}

#[test]
fn a_dialog_keeps_clicks_and_focus_keys_from_another_component_and_the_game() {
    let mut game = Paused::new(TestHudPause::default());
    let corner = egui::pos2(5.0, 5.0);
    game.click(corner);
    assert_eq!(game.cover_clicks(), 1);
    game.tap(egui::Key::Space);
    assert_eq!(game.pause().jumps, 1);

    game.tap(egui::Key::Escape);
    game.tap(egui::Key::Tab);
    game.tap(egui::Key::Space);
    assert_eq!((game.pause().jumps, game.pause().resumed), (1, 1));
    game.click(corner);
    assert_eq!(game.cover_clicks(), 1);
    // That click was outside the dialog.
    assert!(!game.pause().open);
}

#[test]
fn back_on_a_gamepad_asks_a_dialog_to_close_and_is_the_game_s_otherwise() {
    let mut game = Paused::new(TestHudPause::default());
    game.tap_back();
    assert_eq!(game.back(), (1, 1, 3.0));
    game.tap(egui::Key::Escape);
    // The press goes on after the dialog closed.
    game.tap_back();
    assert!(!game.pause().open);
    assert_eq!(game.back(), (1, 1, 3.0));
    game.tap_back();
    assert_eq!(game.back(), (2, 2, 6.0));

    let mut game = Paused::new(TestHudPause {
        open: true,
        fixed: true,
        ..Default::default()
    });
    game.runner.step();
    game.tap_back();
    game.tap(egui::Key::Escape);
    game.click(egui::pos2(5.0, 5.0));
    assert!(game.pause().open);
    assert_eq!((game.pause().jumps, game.pause().opened), (0, 0));
    assert_eq!(game.pause().lift, 0.0);
}

#[test]
fn a_dialog_and_its_tooltip_paint_over_a_component_that_comes_later() {
    let game = Paused::new(TestHudPause {
        open: true,
        ..Default::default()
    });
    let mut hud = SceneHud::default();
    let mut frame = |id: &str| {
        let input = UiInput {
            focus_request: Some(FocusRequest::Focus(id.into())),
            ..Default::default()
        };
        hud.frame(game.runner.scene(), viewport(), input).unwrap()
    };
    let texts = |frame: &UiFrame| {
        let commands = frame.paint_commands.iter();
        let texts = commands.filter_map(|command| match command {
            PaintCommand::Text(text) => Some(text.text.clone()),
            _ => None,
        });
        texts.collect::<Vec<_>>()
    };
    assert_eq!(texts(&frame("resume")), ["cover", "resume", "resume tip"]);
    let dim = Theme::default().dialog_dim;
    let dimmed = frame("resume").paint_commands.iter().any(|command| {
        matches!(command, PaintCommand::FillRect { rect, color, .. }
            if *color == dim && *rect == viewport())
    });
    assert!(dimmed);
}
