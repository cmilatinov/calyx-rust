//! Number, vector and color fields and an option list whose values a component holds.

use super::*;
use crate::scene::GameObject;
use crate::ui::{
    ColorField, ColorPicker, Combobox, ListOption, NumberField, OptionList, VectorField,
};

const ROW_HEIGHT: f32 = 40.0;
const SPEED: f32 = 0.0;
const POSITION: f32 = 1.0;
const TINT: f32 = 2.0;
const SKY: f32 = 3.0;
const SKIES: [&str; 7] = ["Dawn", "Day", "Dusk", "Fog", "Night", "Rain", "Storm"];

/// The fields of an inspector under each other, and how many edits ended.
#[component(uuid = "5b0f2c86-3d1e-4a97-b7c4-0e92d85a6f13", hooks(Update, Hud))]
#[derive(Default, Clone, Debug, PartialEq)]
struct TestHudInspector {
    speed: f64,
    x: f64,
    y: f64,
    red: u32,
    green: u32,
    blue: u32,
    sky: String,
    /// The field whose popover is open.
    open: String,
    edits: u32,
}

impl TestHudInspector {
    fn color(&self) -> UiColor {
        let [r, g, b] = [self.red, self.green, self.blue].map(|part| part as u8);
        UiColor::rgba(r, g, b, 255)
    }
}

impl ComponentUpdate for TestHudInspector {
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        _resources: &mut Resources,
        input: &Input,
    ) {
        this.write(ctx.scene, |inspector| {
            if let Some(speed) = input.hud_number("speed") {
                inspector.speed = speed;
            }
            let position = [inspector.x, inspector.y];
            if let Some([x, y]) = input.hud_vector("position", position) {
                (inspector.x, inspector.y) = (x, y);
            }
            if let Some(color) = input.hud_color("tint-picker") {
                inspector.red = color.r.into();
                inspector.green = color.g.into();
                inspector.blue = color.b.into();
            }
            if let Some(sky) = input.hud_picked("skies") {
                inspector.sky = sky.to_owned();
            }
            for field in ["tint", "sky"] {
                if input.hud_clicked(field) {
                    inspector.open = field.to_owned();
                }
            }
            if input.hud_close_requested("tint-picker") || input.hud_close_requested("skies") {
                inspector.open.clear();
            }
            let ended = ["speed", "position", "tint-picker"];
            inspector.edits += ended
                .map(|id| input.hud_edit_ended(id) as u32)
                .iter()
                .sum::<u32>();
        });
    }
}

impl ComponentHud for TestHudInspector {
    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        ui: &UiContext,
        _viewport: UiRect,
    ) -> Option<Element> {
        let inspector = this.read(ctx.scene, |inspector| inspector.clone())?;
        let picker = (inspector.open == "tint")
            .then(|| ColorPicker::new("tint-picker", inspector.color()).build(ui));
        let skies = (inspector.open == "sky").then(|| {
            let options = SKIES.map(|name| ListOption::new(name, name));
            OptionList::new("skies")
                .options(options)
                .chosen([inspector.sky.as_str()])
                .build(ui)
        });
        let fields = [
            NumberField::new("speed", inspector.speed).step(1.0).build(),
            VectorField::new("position", &[inspector.x, inspector.y])
                .step(1.0)
                .build(ui.theme()),
            ColorField::new("tint", inspector.color())
                .build()
                .children(picker),
            Combobox::new("sky", inspector.sky.as_str())
                .build()
                .children(skies),
        ];
        Some(column().children(fields.map(|field| {
            field
                .width(UiLength::Px(200.0))
                .height(UiLength::Px(ROW_HEIGHT))
        })))
    }
}

struct Inspector {
    runner: HeadlessSceneRunner,
    object: GameObject,
}

impl Inspector {
    fn new() -> Self {
        let mut builder = SceneBuilder::new(crate::test_support::test_registries());
        let object = builder.spawn("inspector");
        builder.add_component(object, TestHudInspector::default());
        let runner = HeadlessSceneRunner::from_scene(builder.finish());
        Self { runner, object }
    }

    fn values(&self) -> TestHudInspector {
        let scene = self.runner.scene();
        scene
            .read_component(self.object, |values: &TestHudInspector| values.clone())
            .unwrap()
    }

    /// Moves the pointer to `x` in `row`, pressed or not, and runs the update that reads
    /// what it did.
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

    fn write(&mut self, text: &str) {
        self.runner
            .enqueue_event(egui::Event::Text(text.to_owned()));
        self.runner.step();
        self.runner.press_key(egui::Key::Enter);
        self.runner.step();
        self.runner.release_key(egui::Key::Enter);
        self.runner.step();
    }
}

#[test]
fn an_update_hook_stores_the_numbers_that_are_dragged_and_typed() {
    let mut inspector = Inspector::new();
    inspector.point(50.0, SPEED, true);
    inspector.point(57.0, SPEED, true);
    assert_eq!(inspector.values().speed, 4.0);
    assert_eq!(inspector.values().edits, 0);
    inspector.point(59.0, SPEED, false);
    assert_eq!(inspector.values().speed, 6.0);
    assert_eq!(inspector.values().edits, 1);

    inspector.click(150.0, POSITION);
    inspector.write("-7.5");
    let values = inspector.values();
    assert_eq!([values.x, values.y], [0.0, -7.5]);
    assert_eq!(inspector.values().edits, 2);
}

#[test]
fn an_update_hook_stores_the_color_that_is_typed() {
    let mut inspector = Inspector::new();
    inspector.click(50.0, TINT);
    assert_eq!(inspector.values().open, "tint");
    // Tab goes over the area, the hue and the alpha to the hex value.
    for _ in 0..4 {
        inspector.runner.press_key(egui::Key::Tab);
        inspector.runner.step();
        inspector.runner.release_key(egui::Key::Tab);
        inspector.runner.step();
    }
    inspector.write("#93cf8e");
    let values = inspector.values();
    assert_eq!(values.color(), UiColor::rgba(147, 207, 142, 255));
    assert_eq!(inspector.values().edits, 1);
    assert_eq!(inspector.values().open, "tint");
}

#[test]
fn an_update_hook_stores_the_option_that_is_searched_for() {
    let mut inspector = Inspector::new();
    inspector.click(50.0, SKY);
    assert_eq!(inspector.values().open, "sky");
    inspector.write("IGH");
    assert_eq!(inspector.values().sky, "Night");
    assert_eq!(inspector.values().open, "");
}
