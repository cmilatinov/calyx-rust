use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::epaint::mutex::RwLock;
use egui_wgpu::wgpu;

use super::SceneHud;
use crate as calyx_engine;
use crate::component::{
    component, ComponentEventContext, ComponentHud, ComponentReadContext, ComponentUpdate,
    HookTarget,
};
use crate::input::{ActionMap, Input, InputBinding};
use crate::resource::Resources;
use crate::scene::Scene;
use crate::test_support::{HeadlessSceneRunner, SceneBuilder, TestAssets};
use crate::ui::{
    button, column, container, image, render_commands, row, sized_box, standalone_ui_context, text,
    ui_context_painted_by, Anchor, BackendOp, ColorRole, ColorRoles, Element, ElementId,
    EventPhase, HudEvents, PaintCommand, PointerEventKind, RecordingBackend, ScrollArea,
    StylePatch, TextField, Theme, UiColor, UiContext, UiEventRecord, UiFont, UiInput, UiLength,
    UiPoint, UiRect, UiSize,
};

mod animations;
mod controls;
mod dialogs;
mod lists;
mod menus;
mod value_fields;

#[component(uuid = "4f0e8d55-6a7c-4b0e-9d61-2c7f6f1f3a10", hooks(Hud))]
#[derive(Default, Clone, Copy)]
struct TestHudCounter {
    value: u32,
    hidden: bool,
}

impl ComponentHud for TestHudCounter {
    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        _ui: &UiContext,
        _viewport: UiRect,
    ) -> Option<Element> {
        let counter = this.read(ctx.scene, |counter| *counter)?;
        (!counter.hidden).then(|| text(format!("count {}", counter.value)))
    }
}

fn viewport() -> UiRect {
    UiRect::from_min_size(UiPoint::new(10.0, 20.0), UiSize::new(640.0, 360.0))
}

fn painted_text(scene: &Scene) -> Option<Vec<String>> {
    let frame = SceneHud::default().frame(scene, viewport(), UiInput::default())?;
    let mut text: Vec<String> = frame
        .paint_commands
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Text(text) => Some(text.text.clone()),
            _ => None,
        })
        .collect();
    text.sort();
    Some(text)
}

#[test]
fn scene_hud_paints_every_hud_component_from_its_live_value() {
    let mut builder = SceneBuilder::new(crate::test_support::test_registries());
    let first = builder.spawn("first");
    let second = builder.spawn("second");
    let hidden = builder.spawn("hidden");
    builder.add_component(
        first,
        TestHudCounter {
            value: 3,
            hidden: false,
        },
    );
    builder.add_component(
        second,
        TestHudCounter {
            value: 7,
            hidden: false,
        },
    );
    builder.add_component(
        hidden,
        TestHudCounter {
            value: 9,
            hidden: true,
        },
    );
    let mut scene = builder.finish();

    assert_eq!(
        painted_text(&scene),
        Some(vec!["count 3".to_string(), "count 7".to_string()])
    );

    let _ = scene.write_component::<TestHudCounter, _>(first, |counter| counter.value = 4);
    assert_eq!(
        painted_text(&scene),
        Some(vec!["count 4".to_string(), "count 7".to_string()])
    );
}

#[test]
fn scene_without_hud_components_paints_nothing() {
    let mut builder = SceneBuilder::new(crate::test_support::test_registries());
    builder.spawn("plain");

    assert_eq!(painted_text(&builder.finish()), None);
}

const HOVERED: UiColor = UiColor::rgba(1, 2, 3, 255);
const PRESSED: UiColor = UiColor::rgba(4, 5, 6, 255);

/// Two buttons in a row, further apart in a narrow viewport, whose clicks its
/// update counts.
#[component(uuid = "d4a7f0c2-8e31-4b6a-a5f9-3c2e1b7d9a64", hooks(Update, Hud))]
#[derive(Default, Clone, Copy)]
struct TestHudButtons {
    left_clicks: u32,
    right_clicks: u32,
}

impl ComponentUpdate for TestHudButtons {
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        _resources: &mut Resources,
        input: &Input,
    ) {
        let (left, right) = (input.hud_clicked("left"), input.hud_clicked("right"));
        this.write(ctx.scene, |buttons| {
            buttons.left_clicks += left as u32;
            buttons.right_clicks += right as u32;
        });
    }
}

impl ComponentHud for TestHudButtons {
    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        _ui: &UiContext,
        viewport: UiRect,
    ) -> Option<Element> {
        this.read(ctx.scene, |_| ())?;
        let buttons = ["left", "right"].map(|id| {
            button(id)
                .id(id)
                .width(UiLength::Px(100.0))
                .height(UiLength::Px(40.0))
                .hover_style(StylePatch::default().background(HOVERED))
                .pressed_style(StylePatch::default().background(PRESSED))
        });
        let gap = if viewport.width() < 640.0 {
            120.0
        } else {
            20.0
        };
        Some(row().gap(gap).children(buttons))
    }
}

fn button_scene() -> (Scene, crate::scene::GameObject) {
    let mut builder = SceneBuilder::new(crate::test_support::test_registries());
    let object = builder.spawn("buttons");
    builder.add_component(object, TestHudButtons::default());
    (builder.finish(), object)
}

fn at(viewport: UiRect, x: f32, y: f32, down: bool) -> UiInput {
    UiInput {
        pointer_position: Some(UiPoint::new(viewport.min.x + x, viewport.min.y + y)),
        pointer_down: down,
        delta_time: 0.0,
        ..Default::default()
    }
}

/// Presses and releases the pointer at `(x, y)` in `viewport`, and returns
/// the backend operations of the pressed frame and the ids clicked.
fn click(
    hud: &mut SceneHud,
    scene: &Scene,
    viewport: UiRect,
    x: f32,
    y: f32,
) -> (Vec<BackendOp<String>>, Vec<ElementId>) {
    hud.frame(scene, viewport, at(viewport, x, y, false));
    let pressed = hud
        .frame(scene, viewport, at(viewport, x, y, true))
        .unwrap();
    let mut backend = RecordingBackend::<String>::default();
    render_commands(
        &mut backend,
        viewport,
        1.0,
        &pressed.paint_commands,
        str::to_owned,
    );
    let released = hud
        .frame(scene, viewport, at(viewport, x, y, false))
        .unwrap();
    (backend.ops, released.clicked_ids().cloned().collect())
}

fn fills(ops: &[BackendOp<String>], color: UiColor) -> Vec<UiRect> {
    ops.iter()
        .filter_map(|op| match op {
            BackendOp::FillRect { rect, color: c, .. } if *c == color => Some(*rect),
            _ => None,
        })
        .collect()
}

#[test]
fn scene_hud_clicks_the_pressed_button_where_the_viewport_lays_it_out() {
    let (scene, _) = button_scene();
    let mut hud = SceneHud::default();
    // At 640 points wide the right button spans 120 to 220.
    let wide = viewport();
    let (ops, clicked) = click(&mut hud, &scene, wide, 170.0, 20.0);
    let right = UiRect::from_min_size(
        UiPoint::new(wide.min.x + 120.0, wide.min.y),
        UiSize::new(100.0, 40.0),
    );
    assert_eq!(fills(&ops, PRESSED), vec![right]);
    assert_eq!(clicked, vec![ElementId::from("right")]);

    // A narrow viewport moves the right button to 220 to 320, so the same
    // point falls between the buttons.
    let narrow = UiRect::from_min_size(wide.min, UiSize::new(400.0, 360.0));
    let (ops, clicked) = click(&mut hud, &scene, narrow, 170.0, 20.0);
    assert!(fills(&ops, PRESSED).is_empty());
    assert!(fills(&ops, HOVERED).is_empty());
    assert!(clicked.is_empty());
    let (_, clicked) = click(&mut hud, &scene, narrow, 270.0, 20.0);
    assert_eq!(clicked, vec![ElementId::from("right")]);
}

#[test]
fn a_press_released_off_the_button_clicks_nothing() {
    let (scene, _) = button_scene();
    let mut hud = SceneHud::default();
    let viewport = viewport();
    hud.frame(&scene, viewport, at(viewport, 50.0, 20.0, true));
    let released = hud
        .frame(&scene, viewport, at(viewport, 170.0, 20.0, false))
        .unwrap();
    assert_eq!(released.clicked_ids().count(), 0);
}

#[test]
fn the_update_after_a_hud_click_reads_it_once() {
    let (scene, object) = button_scene();
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    let counts = |runner: &HeadlessSceneRunner| {
        runner
            .scene()
            .read_component::<TestHudButtons, _, _>(object, |buttons| {
                (buttons.left_clicks, buttons.right_clicks)
            })
            .unwrap()
    };
    // On the runner's 1280 by 720 screen the right button spans 120 to 220.
    let position = egui::pos2(170.0, 20.0);
    runner.move_pointer(position);
    runner.step();
    runner.press_pointer_button(position, egui::PointerButton::Primary);
    runner.step();
    runner.release_pointer_button(position, egui::PointerButton::Primary);
    // The release's HUD frame reports the click after that step's update.
    runner.step();
    assert_eq!(counts(&runner), (0, 0));
    runner.step();
    assert_eq!(counts(&runner), (0, 1));
    runner.step_many(3);
    assert_eq!(counts(&runner), (0, 1));
}

/// An image of the texture `engine/textures/red`, or of a key that names no
/// texture.
#[component(uuid = "7b1d2e94-3f6a-4c58-9e07-5a8c4d2b6f31", hooks(Hud))]
#[derive(Default, Clone, Copy)]
struct TestHudImage {
    missing: bool,
}

impl ComponentHud for TestHudImage {
    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        _ui: &UiContext,
        _viewport: UiRect,
    ) -> Option<Element> {
        let missing = this.read(ctx.scene, |image| image.missing)?;
        let key = if missing {
            "engine/textures/nope"
        } else {
            "engine/textures/red"
        };
        Some(
            image(key)
                .width(UiLength::Px(64.0))
                .height(UiLength::Px(64.0)),
        )
    }
}

/// The textures of the meshes `hud` paints for `scene` in one egui pass.
fn painted_textures(
    ctx: &egui::Context,
    hud: &mut SceneHud,
    scene: &Scene,
) -> Vec<egui::TextureId> {
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        let painter = ctx.layer_painter(egui::LayerId::background());
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 360.0));
        hud.paint(scene, &painter, rect, UiInput::default());
    });
    output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Mesh(mesh) => Some(mesh.texture_id),
            _ => None,
        })
        .collect()
}

#[test]
fn scene_hud_paints_an_image_with_the_texture_its_key_names() {
    let test_assets = TestAssets::engine();
    let mut builder = SceneBuilder::new(test_assets.registries());
    let object = builder.spawn("image");
    builder.add_component(object, TestHudImage { missing: false });
    let scene = builder.finish();
    let device = scene.registries().render_context().device().clone();
    let renderer = Arc::new(RwLock::new(egui_wgpu::Renderer::new(
        &device,
        wgpu::TextureFormat::Rgba8Unorm,
        None,
        1,
        false,
    )));
    let mut hud = SceneHud::default();
    hud.set_renderer(renderer.clone());
    let ctx = egui::Context::default();

    // The image paints nothing while its texture loads in the background.
    let deadline = Instant::now() + Duration::from_secs(30);
    let painted = loop {
        let painted = painted_textures(&ctx, &mut hud, &scene);
        if !painted.is_empty() {
            break painted;
        }
        assert!(Instant::now() < deadline, "the HUD image never loaded");
        std::thread::sleep(Duration::from_millis(5));
    };
    let [id @ egui::TextureId::User(_)] = painted[..] else {
        panic!("the image paints one user texture, got {painted:?}");
    };
    assert!(renderer.read().texture(&id).is_some());
    assert_eq!(painted_textures(&ctx, &mut hud, &scene), vec![id]);

    // Another key that names no texture paints the missing texture.
    let mut builder = SceneBuilder::new(test_assets.registries());
    let object = builder.spawn("missing");
    builder.add_component(object, TestHudImage { missing: true });
    let missing_scene = builder.finish();
    let missing = painted_textures(&ctx, &mut hud, &missing_scene);
    assert_eq!(missing.len(), 1);
    assert_ne!(missing[0], id);
    assert!(renderer.read().texture(&missing[0]).is_some());
}

/// A bar as wide as the text it measures.
#[component(uuid = "2c9a7e10-5b3d-4d8f-8a61-0e4f7b9c6d25", hooks(Hud))]
#[derive(Default, Clone, Copy)]
struct TestHudMeasuredBar;

const MEASURED_TEXT: &str = "Waiting for player 2";
const MEASURED_FONT_SIZE: f32 = 17.3;

impl ComponentHud for TestHudMeasuredBar {
    fn build_hud(
        _this: HookTarget<Self>,
        _ctx: ComponentReadContext,
        ui: &UiContext,
        _viewport: UiRect,
    ) -> Option<Element> {
        let size = ui.measure_text(UiFont::Bold, MEASURED_FONT_SIZE, MEASURED_TEXT);
        Some(
            container()
                .width(UiLength::Px(size.width))
                .height(UiLength::Px(size.height))
                .background(UiColor::WHITE),
        )
    }
}

#[test]
fn a_hud_hook_measures_text_at_the_pixel_density_it_is_painted_at() {
    let test_assets = TestAssets::engine();
    let mut builder = SceneBuilder::new(test_assets.registries());
    let object = builder.spawn("bar");
    builder.add_component(object, TestHudMeasuredBar);
    let scene = builder.finish();
    let mut hud = SceneHud::default();
    let ctx = egui::Context::default();
    let mut input = egui::RawInput::default();
    input
        .viewports
        .entry(input.viewport_id)
        .or_default()
        .native_pixels_per_point = Some(1.5);
    let mut measured = UiSize::ZERO;
    let mut paint = || {
        ctx.run(input.clone(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 360.0));
            hud.paint(&scene, &painter, rect, UiInput::default());
            measured = ui_context_painted_by(ctx).measure_text(
                UiFont::Bold,
                MEASURED_FONT_SIZE,
                MEASURED_TEXT,
            );
        })
    };

    // The HUD's fonts are ready from the second pass on.
    paint();
    let output = paint();

    let bar = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Rect(bar) => Some(bar.rect),
            _ => None,
        })
        .expect("the bar paints");
    assert_eq!(bar.width(), measured.width);
    assert_ne!(
        measured,
        standalone_ui_context().measure_text(UiFont::Bold, MEASURED_FONT_SIZE, MEASURED_TEXT),
        "the pixel density changes the size"
    );
}

/// A name field whose value its update stores, and a jump action it counts.
#[component(uuid = "8b1f2c3d-4e5a-4f60-9a7b-1c2d3e4f5a6b", hooks(Update, Hud))]
#[derive(Default, Clone)]
struct TestHudNameField {
    name: String,
    /// The last value Enter submitted; empty before the first.
    submitted: String,
    jumps: u32,
}

impl ComponentUpdate for TestHudNameField {
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        _resources: &mut Resources,
        input: &Input,
    ) {
        let text = input.hud_text("name").map(str::to_owned);
        let submitted = input.hud_submitted("name").map(str::to_owned);
        let jumped = input.action("jump").just_pressed();
        this.write(ctx.scene, |field| {
            if let Some(text) = text {
                field.name = text;
            }
            if let Some(submitted) = submitted {
                field.submitted = submitted;
            }
            field.jumps += jumped as u32;
        });
    }
}

impl ComponentHud for TestHudNameField {
    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        _ui: &UiContext,
        _viewport: UiRect,
    ) -> Option<Element> {
        let name = this.read(ctx.scene, |field| field.name.clone())?;
        Some(
            TextField::new("name", name)
                .build()
                .width(UiLength::Px(200.0))
                .height(UiLength::Px(40.0)),
        )
    }
}

#[test]
fn a_focused_text_field_takes_typed_keys_from_the_game_and_reports_its_value() {
    let mut builder = SceneBuilder::new(crate::test_support::test_registries());
    let object = builder.spawn("name");
    builder.add_component(object, TestHudNameField::default());
    let mut runner = HeadlessSceneRunner::from_scene(builder.finish());
    let mut map = ActionMap::new();
    map.bind_action("jump", InputBinding::Key(egui::Key::J));
    runner.resources_mut().input.set_action_map(map);
    let field = |runner: &HeadlessSceneRunner| {
        runner
            .scene()
            .read_component::<TestHudNameField, _, _>(object, |field| field.clone())
            .unwrap()
    };
    let type_j = |runner: &mut HeadlessSceneRunner| {
        runner.press_key(egui::Key::J);
        runner.enqueue_event(egui::Event::Text("j".into()));
        runner.step();
        runner.release_key(egui::Key::J);
        runner.step();
    };

    let paste = |runner: &mut HeadlessSceneRunner, text: &str| {
        runner.enqueue_event(egui::Event::Paste(text.into()));
        runner.step();
        runner.step();
    };

    // Unfocused, J is the game's and a paste is nobody's.
    type_j(&mut runner);
    paste(&mut runner, "lost");
    assert_eq!(field(&runner).jumps, 1);
    assert_eq!(field(&runner).name, "");

    let position = egui::pos2(100.0, 20.0);
    runner.move_pointer(position);
    runner.step();
    runner.press_pointer_button(position, egui::PointerButton::Primary);
    runner.step();
    runner.release_pointer_button(position, egui::PointerButton::Primary);
    runner.step();

    // Focused, J types into the field and the game does not jump.
    type_j(&mut runner);
    let typed = field(&runner);
    assert_eq!((typed.name.as_str(), typed.jumps), ("j", 1));

    paste(&mut runner, "oe\n");
    assert_eq!(field(&runner).name, "joe");

    runner.press_key(egui::Key::Enter);
    runner.step();
    runner.step();
    assert_eq!(field(&runner).submitted, "joe");

    // Enter let go of the keyboard, so J is the game's again.
    type_j(&mut runner);
    let after = field(&runner);
    assert_eq!((after.name.as_str(), after.jumps), ("joe", 2));
}

/// Paints a scene's HUD in egui passes with real egui events, as the player and
/// the editor's Game panel do, and keeps what each pass sends to the clipboard.
struct PaintedHud {
    ctx: egui::Context,
    hud: SceneHud,
    scene: Scene,
    time: f64,
}

impl PaintedHud {
    /// Runs one pass, and returns the text it copied and the HUD's events.
    fn pass(&mut self, events: Vec<egui::Event>) -> (Option<String>, HudEvents) {
        self.time += 1.0 / 60.0;
        let raw = egui::RawInput {
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let mut hud_events = HudEvents::default();
        let output = self.ctx.run(raw, |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 360.0));
            hud_events = self
                .hud
                .paint(&self.scene, &painter, rect, SceneHud::input(ctx));
        });
        let commands = output.platform_output.commands;
        let copied = commands.into_iter().find_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text),
            _ => None,
        });
        (copied, hud_events)
    }

    fn click(&mut self, pos: egui::Pos2) {
        for pressed in [true, false] {
            self.pass(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
    }

    fn key(&mut self, key: egui::Key, modifiers: egui::Modifiers) {
        self.pass(vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
    }

    fn copied(&mut self) -> Option<String> {
        self.pass(vec![egui::Event::Copy]).0
    }
}

#[test]
fn copied_and_cut_text_goes_to_the_clipboard_of_the_painting_context() {
    let mut builder = SceneBuilder::new(crate::test_support::test_registries());
    let object = builder.spawn("name");
    let field = TestHudNameField {
        name: "日本 été".into(),
        ..Default::default()
    };
    builder.add_component(object, field);
    let mut hud = PaintedHud {
        ctx: egui::Context::default(),
        hud: SceneHud::default(),
        scene: builder.finish(),
        time: 0.0,
    };
    let end = egui::pos2(190.0, 20.0);
    hud.click(end);
    assert_eq!(hud.copied(), None, "nothing is selected");

    let (shift, command) = (egui::Modifiers::SHIFT, egui::Modifiers::COMMAND);
    hud.key(egui::Key::ArrowLeft, shift);
    hud.key(egui::Key::ArrowLeft, shift);
    assert_eq!(hud.copied().as_deref(), Some("té"));
    hud.key(egui::Key::Home, shift);
    assert_eq!(hud.copied().as_deref(), Some("日本 été"));
    hud.key(egui::Key::ArrowRight, shift);
    assert_eq!(hud.copied().as_deref(), Some("本 été"));
    hud.key(egui::Key::End, shift);
    assert_eq!(hud.copied(), None);
    hud.key(egui::Key::A, command | shift);
    assert_eq!(hud.copied(), None);
    hud.key(egui::Key::A, command);
    assert_eq!(hud.copied().as_deref(), Some("日本 été"));

    // The second of two quick clicks selects the word.
    hud.time += 5.0;
    hud.click(end);
    hud.click(end);
    assert_eq!(hud.copied().as_deref(), Some("été"));
    let (copied, events) = hud.pass(vec![egui::Event::Cut]);
    assert_eq!(copied.as_deref(), Some("été"));
    assert_eq!(events.text[&ElementId::from("name")], "日本 ");
}

/// A chat whose field opens on the "open_chat" action and stays open, above a
/// button, with a jump action it counts.
#[component(uuid = "5d0c9a7e-2b41-4c6f-8e13-9f7a6b5c4d32", hooks(Update, Hud))]
#[derive(Default, Clone)]
struct TestHudChat {
    open: bool,
    draft: String,
    sent: Vec<String>,
    button_clicks: u32,
    jumps: u32,
    field_focused: bool,
}

impl ComponentUpdate for TestHudChat {
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        resources: &mut Resources,
        input: &Input,
    ) {
        let opened = input.action("open_chat").just_pressed();
        if opened {
            resources.input.focus_hud("chat");
        }
        if input.action("close_chat").just_pressed() {
            resources.input.clear_hud_focus();
        }
        this.write(ctx.scene, |chat| {
            chat.open |= opened;
            if let Some(message) = input.hud_submitted("chat") {
                chat.sent.push(message.to_owned());
                chat.draft.clear();
            } else if let Some(draft) = input.hud_text("chat") {
                chat.draft = draft.to_owned();
            }
            chat.button_clicks += input.hud_clicked("button") as u32;
            chat.jumps += input.action("jump").just_pressed() as u32;
            chat.field_focused = input.hud_focused("chat");
        });
    }
}

impl ComponentHud for TestHudChat {
    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        _ui: &UiContext,
        _viewport: UiRect,
    ) -> Option<Element> {
        let chat = this.read(ctx.scene, |chat| chat.clone())?;
        let sized = |node: Element| node.width(UiLength::Px(200.0)).height(UiLength::Px(40.0));
        let button = button("button").id("button");
        let button = sized(button);
        let mut column = column().child(button);
        if chat.open {
            let field = TextField::new("chat", chat.draft)
                .keep_focus_on_submit()
                .build();
            let field = sized(field);
            column = column.child(field);
        }
        Some(column)
    }
}

/// Runs a [`TestHudChat`] with these actions, each bound to its keys.
struct ChatRunner {
    runner: HeadlessSceneRunner,
    object: crate::scene::GameObject,
}

impl ChatRunner {
    fn new(bindings: &[(&str, &[egui::Key])]) -> Self {
        let mut builder = SceneBuilder::new(crate::test_support::test_registries());
        let object = builder.spawn("chat");
        builder.add_component(object, TestHudChat::default());
        let mut runner = HeadlessSceneRunner::from_scene(builder.finish());
        let mut map = ActionMap::new();
        for (action, keys) in bindings {
            map.set_action_bindings(*action, keys.iter().copied().map(InputBinding::Key));
        }
        runner.resources_mut().input.set_action_map(map);
        Self { runner, object }
    }

    /// Presses and releases `key`, typing `text` as the platform would.
    fn tap(&mut self, key: egui::Key, text: &str) {
        self.runner.press_key(key);
        if !text.is_empty() {
            self.runner.enqueue_event(egui::Event::Text(text.into()));
        }
        self.runner.step();
        self.runner.release_key(key);
        self.runner.step();
    }

    fn chat(&self) -> TestHudChat {
        self.runner
            .scene()
            .read_component::<TestHudChat, _, _>(self.object, |chat| chat.clone())
            .unwrap()
    }
}

#[test]
fn a_key_that_opens_a_chat_is_neither_typed_nor_submitted() {
    let keys: &[egui::Key] = &[egui::Key::T, egui::Key::Enter];
    for (key, text) in [(egui::Key::T, "t"), (egui::Key::Enter, "")] {
        let mut chat = ChatRunner::new(&[("open_chat", keys)]);
        chat.tap(key, text);
        assert!(chat.chat().field_focused);
        assert_eq!(chat.chat().draft, "");
        assert!(chat.chat().sent.is_empty());

        chat.tap(egui::Key::H, "h");
        chat.tap(egui::Key::T, "t");
        assert_eq!(chat.chat().draft, "ht");

        // Enter sends it, and the cleared field keeps focus.
        chat.tap(egui::Key::Enter, "");
        assert_eq!(chat.chat().sent, ["ht"]);
        assert_eq!(chat.chat().draft, "");
        assert!(chat.chat().field_focused);
        chat.tap(egui::Key::I, "i");
        assert_eq!(chat.chat().draft, "i");
    }
}

#[test]
fn holding_the_key_that_opens_a_chat_does_not_submit_it() {
    let mut chat = ChatRunner::new(&[("open_chat", &[egui::Key::Enter])]);
    for _ in 0..4 {
        // Without a release in between, egui reports the later ones as
        // repeats.
        chat.runner.press_key(egui::Key::Enter);
        chat.runner.step();
    }
    assert!(chat.chat().field_focused);
    assert!(chat.chat().sent.is_empty());
}

#[test]
fn a_button_focused_with_tab_is_clicked_by_keys_the_game_then_does_not_get() {
    let mut chat = ChatRunner::new(&[
        ("jump", &[egui::Key::Space, egui::Key::J]),
        ("close_chat", &[egui::Key::C]),
    ]);
    chat.tap(egui::Key::Space, " ");
    assert_eq!((chat.chat().jumps, chat.chat().button_clicks), (1, 0));

    chat.tap(egui::Key::Tab, "");
    chat.tap(egui::Key::Space, " ");
    chat.tap(egui::Key::Enter, "");
    assert_eq!((chat.chat().jumps, chat.chat().button_clicks), (1, 2));
    // The game keeps the keys focus does not use.
    chat.tap(egui::Key::J, "j");
    assert_eq!(chat.chat().jumps, 2);

    for release in [egui::Key::Escape, egui::Key::C] {
        let before = chat.chat();
        chat.tap(release, "");
        chat.tap(egui::Key::Space, " ");
        assert_eq!(chat.chat().jumps, before.jumps + 1);
        assert_eq!(chat.chat().button_clicks, before.button_clicks);
        chat.tap(egui::Key::Tab, "");
    }
}

#[test]
fn a_game_that_binds_tab_keeps_it_except_while_the_hud_has_focus() {
    let bindings: &[(&str, &[egui::Key])] =
        &[("jump", &[egui::Key::Tab]), ("open_chat", &[egui::Key::T])];
    let mut chat = ChatRunner::new(bindings);
    chat.tap(egui::Key::Tab, "");
    chat.tap(egui::Key::Enter, "");
    assert_eq!((chat.chat().jumps, chat.chat().button_clicks), (1, 0));

    chat.tap(egui::Key::T, "t");
    chat.tap(egui::Key::Tab, "");
    assert!(!chat.chat().field_focused);
    chat.tap(egui::Key::Enter, "");
    assert_eq!((chat.chat().jumps, chat.chat().button_clicks), (1, 1));

    chat.tap(egui::Key::Escape, "");
    chat.tap(egui::Key::Tab, "");
    assert_eq!(chat.chat().jumps, 2);
}

#[test]
fn a_clicked_button_leaves_the_game_its_keys() {
    let mut chat = ChatRunner::new(&[("jump", &[egui::Key::Space])]);
    let position = egui::pos2(100.0, 20.0);
    chat.runner.move_pointer(position);
    chat.runner.step();
    for pressed in [true, false] {
        chat.runner.enqueue_event(egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        chat.runner.step();
    }
    chat.tap(egui::Key::Space, " ");
    assert_eq!((chat.chat().jumps, chat.chat().button_clicks), (1, 1));
}

/// A list in the top left corner that is longer than its scroll area, and how
/// far the wheel moved for the game.
#[component(uuid = "e3b7c5a1-0d42-4f98-b6e2-71c8d9f04a53", hooks(Update, Hud))]
#[derive(Default, Clone)]
struct TestHudList {
    game_scroll: f32,
}

impl ComponentUpdate for TestHudList {
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        _resources: &mut Resources,
        input: &Input,
    ) {
        let scroll = input.scroll_delta().y;
        this.write(ctx.scene, |list| list.game_scroll += scroll);
    }
}

impl ComponentHud for TestHudList {
    fn build_hud(
        _this: HookTarget<Self>,
        _ctx: ComponentReadContext,
        _ui: &UiContext,
        _viewport: UiRect,
    ) -> Option<Element> {
        let content = sized_box().height(UiLength::Px(5000.0));
        let area = ScrollArea::new("list").build();
        Some(
            area.width(UiLength::Px(200.0))
                .height(UiLength::Px(100.0))
                .child(content),
        )
    }
}

#[test]
fn the_wheel_over_a_scroll_area_scrolls_it_and_not_the_game() {
    let mut builder = SceneBuilder::new(crate::test_support::test_registries());
    let object = builder.spawn("list");
    builder.add_component(object, TestHudList::default());
    let mut runner = HeadlessSceneRunner::from_scene(builder.finish());
    let mut game_scroll_at = |x: f32| {
        runner.move_pointer(egui::pos2(x, 50.0));
        runner.step();
        let read = |runner: &HeadlessSceneRunner| {
            let list = |list: &TestHudList| list.game_scroll;
            runner.scene().read_component(object, list).unwrap()
        };
        let before = read(&runner);
        runner.enqueue_event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -40.0),
            modifiers: egui::Modifiers::NONE,
        });
        // Egui spreads the movement over some frames.
        for _ in 0..30 {
            runner.step();
        }
        read(&runner) - before
    };
    assert_eq!(game_scroll_at(100.0), 0.0);
    assert!(game_scroll_at(300.0) < -30.0);
}

/// A row that spans 0 to 200 with a button over its first 100 points, and the
/// pointer events its update read from both.
#[component(uuid = "a6e2d9b4-51c7-4f3a-9b08-3d7c1e5f8a92", hooks(Update, Hud))]
#[derive(Default, Clone)]
struct TestHudClickableRow {
    row_stops_down: bool,
    button_stops_up: bool,
    #[reflect_skip]
    #[serde(skip)]
    row: Vec<UiEventRecord>,
    #[reflect_skip]
    #[serde(skip)]
    button: Vec<UiEventRecord>,
    row_clicks: u32,
    button_clicks: u32,
}

impl ComponentUpdate for TestHudClickableRow {
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        _resources: &mut Resources,
        input: &Input,
    ) {
        this.write(ctx.scene, |list| {
            list.row.extend(input.hud_pointer_events("row").cloned());
            list.button
                .extend(input.hud_pointer_events("button").cloned());
            list.row_clicks += input.hud_clicked("row") as u32;
            list.button_clicks += input.hud_clicked("button") as u32;
        });
    }
}

impl ComponentHud for TestHudClickableRow {
    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        _ui: &UiContext,
        _viewport: UiRect,
    ) -> Option<Element> {
        let (row_stops_down, button_stops_up) = this.read(ctx.scene, |list| {
            (list.row_stops_down, list.button_stops_up)
        })?;
        let mut button = button("button")
            .id("button")
            .width(UiLength::Px(100.0))
            .height(UiLength::Px(40.0));
        if button_stops_up {
            button = button.stop_going_up(PointerEventKind::Click);
        }
        let mut row = row()
            .id("row")
            .width(UiLength::Px(200.0))
            .height(UiLength::Px(40.0))
            .child(button);
        if row_stops_down {
            row = row.stop_going_down(PointerEventKind::Click);
        }
        Some(row)
    }
}

const ON_BUTTON: egui::Pos2 = egui::pos2(50.0, 20.0);
const ON_ROW: egui::Pos2 = egui::pos2(150.0, 20.0);

struct RowRunner {
    runner: HeadlessSceneRunner,
    object: crate::scene::GameObject,
}

impl RowRunner {
    fn new(row: TestHudClickableRow) -> Self {
        let mut builder = SceneBuilder::new(crate::test_support::test_registries());
        let object = builder.spawn("row");
        builder.add_component(object, row);
        let runner = HeadlessSceneRunner::from_scene(builder.finish());
        Self { runner, object }
    }

    /// Runs the HUD frame of the input so far and the update that reads it,
    /// and returns the component with only that update's events and clicks.
    fn read(&mut self) -> TestHudClickableRow {
        self.runner.step();
        let clear = |list: &mut TestHudClickableRow| {
            (list.row, list.button) = Default::default();
            (list.row_clicks, list.button_clicks) = Default::default();
        };
        let _ = self
            .runner
            .scene_mut()
            .write_component::<TestHudClickableRow, _>(self.object, clear);
        self.runner.step();
        self.runner
            .scene()
            .read_component::<TestHudClickableRow, _, _>(self.object, |list| list.clone())
            .unwrap()
    }

    fn move_to(&mut self, position: egui::Pos2) -> TestHudClickableRow {
        self.runner.move_pointer(position);
        self.read()
    }

    fn press(&mut self, position: egui::Pos2) -> TestHudClickableRow {
        self.runner
            .press_pointer_button(position, egui::PointerButton::Primary);
        self.read()
    }

    fn release(&mut self, position: egui::Pos2) -> TestHudClickableRow {
        self.runner
            .release_pointer_button(position, egui::PointerButton::Primary);
        self.read()
    }

    /// Clicks at `position` with the pointer.
    fn click(&mut self, position: egui::Pos2) -> TestHudClickableRow {
        self.move_to(position);
        self.press(position);
        self.release(position)
    }

    /// Clicks the button with Tab and Enter. The row is the first tab stop.
    fn click_button_with_keys(&mut self) -> TestHudClickableRow {
        for _ in 0..2 {
            self.runner.press_key(egui::Key::Tab);
            self.read();
            self.runner.release_key(egui::Key::Tab);
            self.read();
        }
        self.runner.press_key(egui::Key::Enter);
        self.read()
    }
}

/// Each event's kind, phase and the element it started on.
fn summary(events: &[UiEventRecord]) -> Vec<(PointerEventKind, EventPhase, &str)> {
    events
        .iter()
        .map(|event| (event.kind, event.phase, event.target.as_str()))
        .collect()
}

/// `kinds` as an element reads them that is around the button.
fn around_button(kinds: &[PointerEventKind]) -> Vec<(PointerEventKind, EventPhase, &'static str)> {
    let phases = [EventPhase::Capture, EventPhase::Bubble];
    kinds
        .iter()
        .flat_map(|&kind| phases.map(|phase| (kind, phase, "button")))
        .collect()
}

/// `kinds` as an element reads them that they started on.
fn started_on<'a>(
    id: &'a str,
    kinds: &[PointerEventKind],
) -> Vec<(PointerEventKind, EventPhase, &'a str)> {
    kinds
        .iter()
        .map(|&kind| (kind, EventPhase::Target, id))
        .collect()
}

#[test]
fn an_update_reads_every_pointer_event_of_an_element_and_those_inside_it() {
    use PointerEventKind::*;
    let mut row = RowRunner::new(TestHudClickableRow::default());

    // An enter or a leave is each element's own.
    let read = row.move_to(ON_BUTTON);
    assert_eq!(
        summary(&read.button),
        started_on("button", &[PointerEnter, PointerMove])
    );
    let mut entered = started_on("row", &[PointerEnter]);
    entered.extend(around_button(&[PointerMove]));
    assert_eq!(summary(&read.row), entered);

    let read = row.press(ON_BUTTON);
    assert_eq!(summary(&read.button), started_on("button", &[PointerDown]));
    assert_eq!(summary(&read.row), around_button(&[PointerDown]));

    let read = row.move_to(ON_BUTTON + egui::vec2(10.0, 0.0));
    let kinds = [PointerMove, DragStart, Drag];
    assert_eq!(summary(&read.button), started_on("button", &kinds));
    assert_eq!(summary(&read.row), around_button(&kinds));

    let read = row.release(ON_BUTTON + egui::vec2(10.0, 0.0));
    let kinds = [PointerUp, Click, DragEnd];
    assert_eq!(summary(&read.button), started_on("button", &kinds));
    assert_eq!(summary(&read.row), around_button(&kinds));

    let read = row.move_to(ON_ROW);
    assert_eq!(summary(&read.button), started_on("button", &[PointerLeave]));
    assert_eq!(summary(&read.row), started_on("row", &[PointerMove]));

    let read = row.move_to(egui::pos2(300.0, 300.0));
    assert!(read.button.is_empty());
    assert_eq!(summary(&read.row), started_on("row", &[PointerLeave]));

    // Each event is read once.
    let read = row.read();
    assert!(read.row.is_empty() && read.button.is_empty());
}

/// The clicks among `events`.
fn clicks(events: &[UiEventRecord]) -> Vec<(PointerEventKind, EventPhase, &str)> {
    let mut clicks = summary(events);
    clicks.retain(|(kind, ..)| *kind == PointerEventKind::Click);
    clicks
}

/// Clicks the button of a fresh `row`, once with the pointer and once with
/// the keyboard.
fn button_clicks(row: &TestHudClickableRow) -> [TestHudClickableRow; 2] {
    [
        RowRunner::new(row.clone()).click(ON_BUTTON),
        RowRunner::new(row.clone()).click_button_with_keys(),
    ]
}

#[test]
fn a_click_on_a_button_reaches_the_clickable_row_around_it() {
    for read in button_clicks(&TestHudClickableRow::default()) {
        assert_eq!(
            clicks(&read.button),
            started_on("button", &[PointerEventKind::Click])
        );
        assert_eq!(clicks(&read.row), around_button(&[PointerEventKind::Click]));
        assert_eq!((read.row_clicks, read.button_clicks), (0, 1));
    }
}

#[test]
fn a_button_that_stops_its_clicks_going_up_keeps_them_from_the_row() {
    let stopping = TestHudClickableRow {
        button_stops_up: true,
        ..Default::default()
    };
    for read in button_clicks(&stopping) {
        assert_eq!(
            clicks(&read.button),
            started_on("button", &[PointerEventKind::Click])
        );
        // The row saw the click only on its way down.
        assert_eq!(
            clicks(&read.row),
            [(PointerEventKind::Click, EventPhase::Capture, "button")]
        );
        assert_eq!((read.row_clicks, read.button_clicks), (0, 1));
    }

    let read = RowRunner::new(stopping).click(ON_ROW);
    assert_eq!(
        clicks(&read.row),
        started_on("row", &[PointerEventKind::Click])
    );
    assert_eq!((read.row_clicks, read.button_clicks), (1, 0));
}

#[test]
fn a_row_that_stops_clicks_going_down_keeps_them_from_its_button() {
    let stopping = TestHudClickableRow {
        row_stops_down: true,
        ..Default::default()
    };
    for read in button_clicks(&stopping) {
        assert!(clicks(&read.button).is_empty());
        assert_eq!(
            clicks(&read.row),
            [(PointerEventKind::Click, EventPhase::Capture, "button")]
        );
        assert_eq!((read.row_clicks, read.button_clicks), (0, 0));
    }
}

/// A button in a theme with `accent`, scaled with the view when `scaled`.
#[component(uuid = "5d1c0a7e-93b4-4e0f-8f0a-7c2b6e4d9a18", hooks(Hud))]
#[derive(Default, Clone, Copy)]
struct TestHudThemed {
    accent: u8,
    scaled: bool,
}

impl ComponentHud for TestHudThemed {
    fn theme(this: HookTarget<Self>, ctx: ComponentReadContext) -> Theme {
        let hud = this.read(ctx.scene, |hud| *hud).unwrap();
        let accent = UiColor::rgba(hud.accent, 0, 0, 255);
        let theme = Theme::new(ColorRoles {
            primary: ColorRole::new(accent, UiColor::WHITE),
            ..Default::default()
        });
        if hud.scaled {
            theme.scaled_to(UiSize::new(1280.0, 720.0), 0.1)
        } else {
            theme
        }
    }

    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        ui: &UiContext,
        viewport: UiRect,
    ) -> Option<Element> {
        let hud = this.read(ctx.scene, |hud| *hud)?;
        let play = button("Play")
            .id(format!("play-{}", hud.accent))
            .look(ui.theme().buttons.primary)
            .width(UiLength::Px(viewport.width() * 0.5))
            .height(UiLength::Px(100.0));
        let anchor = if hud.scaled {
            Anchor::BottomRight
        } else {
            Anchor::TopLeft
        };
        Some(play.anchor(anchor))
    }
}

#[test]
fn each_component_has_its_own_theme_and_scale() {
    let test_assets = TestAssets::engine();
    let mut builder = SceneBuilder::new(test_assets.registries());
    for (accent, scaled) in [(100, false), (200, true)] {
        let object = builder.spawn("hud");
        builder.add_component(object, TestHudThemed { accent, scaled });
    }
    let scene = builder.finish();
    let mut hud = SceneHud::default();

    let frame = hud
        .frame(&scene, viewport(), UiInput::default())
        .expect("both components draw");
    let mut fills: Vec<_> = frame
        .paint_commands
        .iter()
        .filter_map(|command| match command {
            PaintCommand::FillRect { rect, color, .. } => Some((color.r, *rect)),
            _ => None,
        })
        .collect();
    fills.sort_by_key(|(accent, _)| *accent);
    let rect = |x, y, w, h| UiRect::from_min_size(UiPoint::new(x, y), UiSize::new(w, h));
    // The view starts at (10, 20) and is half the size the second theme is for.
    let expected = [
        (100, rect(10.0, 20.0, 320.0, 100.0)),
        (200, rect(330.0, 330.0, 320.0, 50.0)),
    ];
    assert_eq!(fills, expected);

    let mut click = |x, y| {
        let [_, _, released] = [false, true, false].map(|pointer_down| {
            let input = UiInput {
                pointer_position: Some(UiPoint::new(x, y)),
                pointer_down,
                ..Default::default()
            };
            hud.frame(&scene, viewport(), input).unwrap()
        });
        released.hud_events().clicked
    };
    assert_eq!(click(12.0, 118.0), [ElementId::from("play-100")]);
    assert_eq!(click(332.0, 332.0), [ElementId::from("play-200")]);
    assert_eq!(click(332.0, 328.0), []);
}
