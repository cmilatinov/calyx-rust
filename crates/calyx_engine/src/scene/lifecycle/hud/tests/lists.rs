//! A component with a list in a split, whose rows can be dragged onto each other.

use super::*;
use crate::ui::{List, Split};

const ROWS: usize = 10_000;

#[component(uuid = "c2d7a8f4-61be-4f0b-9a35-84e0d1b76c29", hooks(Update, Hud))]
#[derive(Default, Clone, PartialEq, Debug)]
struct TestHudObjects {
    share: f32,
    /// The row dropped, and the one it was dropped on.
    dropped: String,
    over: u32,
    focused_far_row: bool,
}

impl ComponentUpdate for TestHudObjects {
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        resources: &mut Resources,
        input: &Input,
    ) {
        if input.hud_clicked("row-3") {
            resources.input.show_hud_row("objects", 7_000);
            resources.input.focus_hud("row-7000");
        }
        this.write(ctx.scene, |objects| {
            if let Some(shares) = input.hud_split("split") {
                objects.share = shares[0];
            }
            objects.over += input.hud_dragged_over("row-2").is_some() as u32;
            if let Some((value, _)) = input.hud_dropped_on("row-2") {
                objects.dropped.clone_from(&value.value);
            }
            objects.focused_far_row |= input.hud_focused("row-7000");
        });
    }
}

impl ComponentHud for TestHudObjects {
    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        ui: &UiContext,
        _viewport: UiRect,
    ) -> Option<Element> {
        let share = this.read(ctx.scene, |objects| objects.share)?;
        let list = List::new("objects", 20.0, ROWS).build(ui, |index| {
            let id = format!("row-{index}");
            let row = row().draggable("object", &id).accept_drops(["object"]);
            row.id(id)
        });
        let split = Split::row("split")
            .pane(share, 50.0, list)
            .pane(1.0 - share, 50.0, column());
        Some(split.build().gap(10.0).width(UiLength::Px(410.0)))
    }
}

#[test]
fn a_component_reads_its_list_split_and_drops() {
    let mut builder = SceneBuilder::new(crate::test_support::test_registries());
    let object = builder.spawn("objects");
    let objects = TestHudObjects {
        share: 0.5,
        ..Default::default()
    };
    builder.add_component(object, objects);
    let mut runner = HeadlessSceneRunner::from_scene(builder.finish());
    let state = |runner: &HeadlessSceneRunner| {
        let scene = runner.scene();
        scene
            .read_component(object, |objects: &TestHudObjects| objects.clone())
            .unwrap()
    };
    let to = |runner: &mut HeadlessSceneRunner, x: f32, y: f32, pressed: Option<bool>| {
        let pos = egui::pos2(x, y);
        runner.move_pointer(pos);
        if let Some(pressed) = pressed {
            runner.enqueue_event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        runner.step();
    };
    runner.step();
    to(&mut runner, 205.0, 5.0, Some(true));
    to(&mut runner, 105.0, 5.0, None);
    to(&mut runner, 105.0, 5.0, Some(false));
    runner.step();
    assert_eq!(state(&runner).share, 0.25);

    to(&mut runner, 50.0, 10.0, Some(true));
    to(&mut runner, 50.0, 50.0, None);
    to(&mut runner, 50.0, 50.0, Some(false));
    runner.step();
    let dropped = state(&runner);
    assert_eq!((dropped.dropped.as_str(), dropped.over), ("row-0", 1));

    to(&mut runner, 50.0, 70.0, Some(true));
    to(&mut runner, 50.0, 70.0, Some(false));
    runner.step();
    runner.step();
    runner.step();
    assert!(state(&runner).focused_far_row);
}
