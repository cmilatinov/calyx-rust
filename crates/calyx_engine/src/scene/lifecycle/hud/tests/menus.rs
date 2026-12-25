//! A menu that a right click opens, in a game with bindings of its own.

use super::*;
use crate::ui::{Menu, MenuItem, UiPoint};

#[component(uuid = "7b1f4e92-3c5a-4d08-b6e7-2a9d8c0f1e53", hooks(Update, Hud))]
#[derive(Default, Clone, Copy)]
struct TestHudUnit {
    open: bool,
    /// Where the menu opened.
    x: f32,
    y: f32,
    sold: u32,
    /// How often the game's own action on the down arrow began.
    moves: u32,
}

impl ComponentUpdate for TestHudUnit {
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        _resources: &mut Resources,
        input: &Input,
    ) {
        this.write(ctx.scene, |unit| {
            if input.hud_close_requested("unit-menu") {
                unit.open = false;
            }
            if let Some(point) = input.hud_right_clicked("unit") {
                (unit.open, unit.x, unit.y) = (true, point.x, point.y);
            }
            unit.sold += input.hud_clicked("sell") as u32;
            unit.moves += input.action("move").just_pressed() as u32;
        });
    }
}

impl ComponentHud for TestHudUnit {
    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        _ui: &UiContext,
        _viewport: UiRect,
    ) -> Option<Element> {
        let state = this.read(ctx.scene, |unit| *unit)?;
        let menu = state.open.then(|| {
            let at = UiPoint::new(state.x, state.y);
            let items = [MenuItem::new("move", "Move"), MenuItem::new("sell", "Sell")];
            Menu::new("unit-menu").items(items).at(at).build()
        });
        let unit = button("unit").id("unit").children(menu);
        Some(unit.width(UiLength::Px(200.0)).height(UiLength::Px(50.0)))
    }
}

#[test]
fn a_right_click_opens_a_menu_whose_keys_stay_from_the_game() {
    let mut builder = SceneBuilder::new(crate::test_support::test_registries());
    let object = builder.spawn("unit");
    builder.add_component(object, TestHudUnit::default());
    let mut runner = HeadlessSceneRunner::from_scene(builder.finish());
    let mut map = ActionMap::new();
    map.bind_action("move", InputBinding::Key(egui::Key::ArrowDown));
    runner.resources_mut().input.set_action_map(map);
    let unit = |runner: &HeadlessSceneRunner| {
        let scene = runner.scene();
        scene
            .read_component(object, |unit: &TestHudUnit| *unit)
            .unwrap()
    };
    let tap = |runner: &mut HeadlessSceneRunner, key| {
        runner.press_key(key);
        runner.step();
        runner.release_key(key);
        runner.step();
    };
    tap(&mut runner, egui::Key::ArrowDown);
    assert_eq!(unit(&runner).moves, 1);

    let pos = egui::pos2(60.0, 20.0);
    runner.move_pointer(pos);
    for pressed in [true, false] {
        runner.enqueue_event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        runner.step();
    }
    runner.step();
    let opened = unit(&runner);
    assert_eq!((opened.open, opened.x, opened.y), (true, 60.0, 20.0));
    runner.step();

    tap(&mut runner, egui::Key::ArrowDown);
    tap(&mut runner, egui::Key::ArrowDown);
    tap(&mut runner, egui::Key::Enter);
    let after = unit(&runner);
    assert_eq!((after.sold, after.open, after.moves), (1, false, 1));
}
