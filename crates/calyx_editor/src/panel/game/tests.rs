use super::{
    aspect_label, cursor_grabbed_after_input, game_image, game_response, has_pointer,
    hold_egui_focus, show_hud_cursor, store_mute, stored_mute, PanelGame, ASPECT, ASPECT_LIST,
    MUTE,
};
use crate::app_state::tests::test_state;
use crate::panel::Panel;
use crate::ui::test_screen::{rect, texts, TestScreen};
use crate::ui::to_egui_rect;
use crate::EditorAppState;
use calyx_engine::component;
use calyx_engine::component::{ComponentHud, ComponentReadContext, HookTarget};
use calyx_engine::input::{Input, InputState};
use calyx_engine::math::Transform;
use calyx_engine::render::Camera;
use calyx_engine::scene::SceneHud;
use calyx_engine::test_support::TestAssets;
use calyx_engine::ui::{
    button, column, standalone_ui_context, Element, PaintCommand, ScrollArea, TextField, Theme,
    UiContext, UiCursor, UiHost, UiInput, UiKey, UiKeyboardEvent, UiLength, UiPoint, UiRect,
};
use egui::{pos2, vec2, Event, Pos2, Rect, Response, Vec2};

/// A HUD with a text field, and a list of which one of its two buttons shows.
#[component(uuid = "5e0c3d1a-9b7f-4a26-8c44-d21f6a7be903", hooks(Hud))]
#[derive(Default)]
struct Form;

impl ComponentHud for Form {
    fn build_hud(
        _this: HookTarget<Self>,
        _ctx: ComponentReadContext,
        _ui: &UiContext,
        _viewport: UiRect,
    ) -> Option<Element> {
        let sized = |element: Element| {
            let element = element.width(UiLength::Px(100.0));
            element.height(UiLength::Px(40.0)).flex_shrink(0.0)
        };
        let list = ScrollArea::new("list").build();
        let list = sized(list).children(["first", "second"].map(|id| sized(button("").id(id))));
        let name = TextField::new("name", "").build();
        Some(column().children([list, sized(name)]))
    }
}

#[test]
fn clicks_text_and_the_wheel_reach_the_hud() {
    let assets = TestAssets::engine();
    let root = assets.engine_root();
    let mut state = test_state(root.parent().unwrap(), vec![root.to_path_buf()], false);
    let scene = state.session.game.scenes.current_scene_mut();
    let object = scene.create(None, None);
    scene.add_component(object, Form);
    state.view.game_aspect = None;

    let (ctx, mut panel) = (egui::Context::default(), PanelGame::default());
    // What was clicked, and the text.
    let mut frame = |events| {
        let window = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0));
        let raw = egui::RawInput {
            screen_rect: Some(window),
            events,
            ..Default::default()
        };
        let mut result = (None, None);
        let _ = ctx.run(raw, |ctx| {
            let builder = egui::UiBuilder::new().max_rect(window);
            let mut ui = egui::Ui::new(ctx.clone(), "panel".into(), builder);
            panel.ui(&mut ui, &mut state);
            let view = state.view.game_response.clone();
            let input = &mut state.session.game.resources.input;
            let input = Input::from_ctx(ctx, view.as_ref(), input, true);
            let clicked = ["first", "second"].into_iter();
            let clicked = clicked.filter(|id| input.hud_clicked(id)).last();
            result = (clicked, input.hud_text("name").map(str::to_owned));
        });
        result
    };
    let button = |pos, pressed| {
        vec![Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }]
    };
    let (list, name) = (pos2(50.0, 20.0), pos2(50.0, 60.0));
    frame(vec![Event::PointerMoved(list)]);
    frame(Vec::new());
    frame(button(list, true));
    assert_eq!(frame(button(list, false)).0, Some("first"));

    frame(vec![Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -40.0),
        modifiers: egui::Modifiers::NONE,
    }]);
    // Egui spreads the wheel over some frames.
    for _ in 0..30 {
        frame(Vec::new());
    }
    frame(button(list, true));
    assert_eq!(frame(button(list, false)).0, Some("second"));

    frame(vec![Event::PointerMoved(name)]);
    frame(button(name, true));
    frame(button(name, false));
    let (_, text) = frame(vec![Event::Text("Ada".into())]);
    assert_eq!(text.as_deref(), Some("Ada"));
}

#[test]
fn project_window_dimensions_show_their_aspect_instead_of_none() {
    assert_eq!(aspect_label(Some((1920, 1080))), "16:9");
    assert_eq!(aspect_label(Some((1600, 900))), "16:9");
    assert_eq!(aspect_label(Some((4, 3))), "4:3");
    assert_eq!(aspect_label(Some((21, 9))), "21:9");
    assert_eq!(aspect_label(Some((1000, 700))), "10:7");
    assert_eq!(aspect_label(None), "None");
}

/// Where the panel paints the game's image in `room`.
fn painted_image(room: Rect, aspect: Option<(u32, u32)>, pixels_per_point: f32) -> Option<Rect> {
    let viewport = UiRect {
        min: UiPoint::new(room.min.x, room.min.y),
        max: UiPoint::new(room.max.x, room.max.y),
    };
    let (context, input) = (standalone_ui_context(), UiInput::default());
    let build = |_: &_| game_image(aspect, pixels_per_point);
    let frame = UiHost::default().build_frame(&context, viewport, input, &Theme::default(), build);
    frame
        .paint_commands
        .iter()
        .find_map(|command| match command {
            PaintCommand::Image { rect, .. } => Some(to_egui_rect(*rect)),
            _ => None,
        })
}

fn image_frame(
    ctx: &egui::Context,
    size: Vec2,
    aspect: Option<(u32, u32)>,
    pixels_per_point: f32,
    pointer: Option<Pos2>,
) -> Response {
    let mut raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(43.0, 57.0), size)),
        events: pointer.into_iter().map(Event::PointerMoved).collect(),
        ..Default::default()
    };
    let viewport = raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
    viewport.native_pixels_per_point = Some(pixels_per_point);
    // Window dimensions need not match the area egui gives its panels.
    viewport.inner_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0)));
    let mut response = None;
    let mut painted = None;
    let _ = ctx.run(raw, |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let image = game_response(ui, aspect);
                painted = painted_image(ui.max_rect(), aspect, ctx.pixels_per_point());
                let mut state = InputState::default();
                let input = Input::from_ctx(ctx, Some(&image), &mut state, true);
                let (min, max) = (image.rect.min, image.rect.max);
                let surface = UiRect {
                    min: UiPoint::new(min.x, min.y),
                    max: UiPoint::new(max.x, max.y),
                };
                assert_eq!(input.surface_rect(), Some(surface));
                if let Some(pointer) = pointer {
                    assert_eq!(
                        input.pointer_pos(),
                        Some(UiPoint::new(pointer.x, pointer.y))
                    );
                    let hud_pointer = SceneHud::pointer_input(ui.ctx()).pointer_position.unwrap();
                    assert_eq!((hud_pointer.x, hud_pointer.y), (pointer.x, pointer.y));
                    assert_pointer_projects_to_image(ctx, &input, image.rect);
                }
                response = Some(image);
            });
    });
    let response = response.unwrap();
    assert_eq!(
        painted,
        Some(response.rect),
        "input and HUD must occupy the painted image"
    );
    response
}

fn assert_pointer_projects_to_image(ctx: &egui::Context, input: &Input, rect: Rect) {
    let pointer = input.pointer_pos().unwrap();
    let pointer = pos2(pointer.x, pointer.y);
    let local = pointer - rect.min;
    let transform = Transform::default();
    let input_camera = Camera::new(rect.aspect_ratio(), 64.0_f32.to_radians(), 0.1, 100.0);
    let ray = input_camera
        .screen_ray(
            &transform,
            nalgebra_glm::vec2(local.x, local.y),
            nalgebra_glm::vec2(rect.width(), rect.height()),
        )
        .unwrap();
    let (width, height) = EditorAppState::physical_size(ctx, rect.size());
    assert!((width as f32 - rect.width() * ctx.pixels_per_point()).abs() < 0.001);
    assert!((height as f32 - rect.height() * ctx.pixels_per_point()).abs() < 0.001);
    let render_camera = Camera::new(
        width as f32 / height as f32,
        64.0_f32.to_radians(),
        0.1,
        100.0,
    );
    let world = ray.origin + ray.direction * 10.0;
    let clip = render_camera.projection * world.push(1.0);
    let pixel = vec2(
        (clip.x / clip.w + 1.0) * 0.5 * width as f32,
        (1.0 - clip.y / clip.w) * 0.5 * height as f32,
    );
    let screen = rect.min + pixel / ctx.pixels_per_point();
    assert!((screen - pointer).length() < 0.01);
}

#[test]
fn game_image_input_matches_rendering_after_resize_aspect_and_dpi_changes() {
    let ctx = egui::Context::default();
    for pixels_per_point in [1.0, 1.25, 1.5, 2.0] {
        for (size, aspect) in [
            (vec2(1650.25, 746.5), Some((1920, 1080))),
            (vec2(800.5, 1100.25), Some((16, 9))),
            (vec2(1300.0, 700.0), None),
            (vec2(1100.0, 700.0), Some((4, 3))),
            (vec2(1100.0, 700.0), Some((21, 9))),
        ] {
            let image = image_frame(&ctx, size, aspect, pixels_per_point, None);
            // Corners, edge midpoints and centre all go through gameplay's
            // response and camera projection, then back through the texture.
            for y in [0.0, 0.5, 1.0] {
                for x in [0.0, 0.5, 1.0] {
                    let pointer = image.rect.min + image.rect.size() * vec2(x, y);
                    image_frame(&ctx, size, aspect, pixels_per_point, Some(pointer));
                }
            }
        }
    }
}

#[test]
fn letterbox_bars_are_outside_the_game_input_surface() {
    let ctx = egui::Context::default();
    let size = vec2(1200.0, 600.0);
    let aspect = Some((4, 3));
    let image = image_frame(&ctx, size, aspect, 1.0, None);
    assert_eq!(image.rect.size(), vec2(800.0, 600.0));
    let bar = image.rect.left_center() - vec2(50.0, 0.0);
    // Interaction is decided against the previous frame's widgets.
    image_frame(&ctx, size, aspect, 1.0, Some(bar));
    assert!(!image_frame(&ctx, size, aspect, 1.0, Some(bar)).hovered());
    image_frame(&ctx, size, aspect, 1.0, Some(image.rect.center()));
    assert!(image_frame(&ctx, size, aspect, 1.0, Some(image.rect.center())).hovered());
}

#[test]
fn the_hud_has_the_pointer_only_while_it_is_the_game_views() {
    let ctx = egui::Context::default();
    // A panel of the editor to the left of the game view.
    let frame = |events: Vec<Event>| {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 100.0))),
            events,
            ..Default::default()
        };
        let mut on_game = false;
        let output = ctx.run(raw, |ctx| {
            egui::SidePanel::left("panel")
                .exact_width(200.0)
                .show(ctx, |ui| {
                    ui.allocate_response(ui.available_size(), egui::Sense::click_and_drag());
                });
            egui::CentralPanel::default().show(ctx, |ui| {
                let view = game_response(ui, None);
                on_game = has_pointer(&view);
                show_hud_cursor(&view, Some(UiCursor::Hand));
            });
        });
        let shows_hand = output.platform_output.cursor_icon == egui::CursorIcon::PointingHand;
        assert_eq!(shows_hand, on_game);
        on_game
    };
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let (panel, game) = (pos2(80.0, 50.0), pos2(300.0, 50.0));
    // Egui finds what is under the pointer in the frame before.
    frame(vec![Event::PointerMoved(panel)]);
    assert!(!frame(Vec::new()));
    frame(vec![Event::PointerMoved(game)]);
    assert!(frame(Vec::new()));
    // A press that began on the game view stays its own over the panel.
    frame(vec![button(game, true)]);
    frame(vec![Event::PointerMoved(panel)]);
    assert!(frame(Vec::new()));
    // Its end still reaches the HUD, which would hold the press otherwise.
    assert!(frame(vec![button(panel, false)]));
    assert!(!frame(Vec::new()));
    // A drag from elsewhere, such as one of a tab, does not reach the game.
    frame(vec![button(panel, true)]);
    frame(vec![Event::PointerMoved(game)]);
    assert!(!frame(Vec::new()));
    frame(vec![button(game, false)]);
    assert!(frame(Vec::new()));
}

#[test]
fn the_toolbar_sets_the_aspect_and_mutes_the_game() {
    let assets = TestAssets::engine();
    let root = assets.engine_root();
    let mut state = test_state(root.parent().unwrap(), vec![root.to_path_buf()], false);
    let (mut screen, mut panel) = (TestScreen::new(500.0, 400.0), PanelGame::default());

    state.view.game_aspect = Some((1920, 1080));
    let frame = screen.show(&mut panel, &mut state);
    assert!(texts(&frame).contains(&"16:9"));

    screen.click(&mut panel, &mut state, ASPECT);
    assert!(texts(&screen.show(&mut panel, &mut state)).contains(&"4:3"));
    screen.key(&mut panel, &mut state, UiKey::ArrowUp);
    screen.key(&mut panel, &mut state, UiKey::Enter);
    assert_eq!(state.view.game_aspect, Some((4, 3)));
    let frame = screen.show(&mut panel, &mut state);
    assert!(
        rect(&frame, ASPECT_LIST).is_none(),
        "a pick closes the list"
    );

    for muted in [true, false] {
        screen.click(&mut panel, &mut state, MUTE);
        assert_eq!(state.session.game.audio.muted, muted);
    }
}

#[test]
fn clicking_the_game_viewport_grabs_input() {
    assert!(cursor_grabbed_after_input(false, true, true, false));
}

#[test]
fn clicking_outside_the_game_viewport_releases_input() {
    assert!(!cursor_grabbed_after_input(true, false, true, false));
}

#[test]
fn escape_releases_game_viewport_input() {
    assert!(!cursor_grabbed_after_input(true, false, false, true));
}

#[test]
fn tab_and_arrows_do_not_move_egui_focus_off_a_grabbed_game_view() {
    let ctx = egui::Context::default();
    // A panel with a text box before and after the game view, as the editor
    // docks others round it.
    let frame = |keys: &[egui::Key]| {
        let events = keys
            .iter()
            .map(|&key| Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
            .collect();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640.0, 360.0))),
            events,
            ..Default::default()
        };
        let mut other_focused = false;
        let _ = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let before = ui.text_edit_singleline(&mut String::new());
                let game = ui.allocate_response(vec2(100.0, 100.0), egui::Sense::click_and_drag());
                hold_egui_focus(&game);
                let after = ui.text_edit_singleline(&mut String::new());
                other_focused = before.has_focus() || after.has_focus();
            });
        });
        other_focused
    };
    for _ in 0..3 {
        frame(&[]);
    }
    for key in [
        egui::Key::Tab,
        egui::Key::ArrowDown,
        egui::Key::ArrowUp,
        egui::Key::Tab,
    ] {
        assert!(!frame(&[key]), "{key:?} moved egui's focus");
        assert!(!frame(&[]), "{key:?} moved egui's focus a frame later");
    }
}

#[test]
fn copy_cut_and_paste_reach_the_hud_only_while_the_game_holds_the_keyboard() {
    let keyboard = |game_focused| {
        let raw = egui::RawInput {
            events: vec![Event::Copy, Event::Cut, Event::Paste("é".into())],
            ..Default::default()
        };
        let mut keyboard = Vec::new();
        let _ = egui::Context::default().run(raw, |ctx| {
            keyboard = InputState::default().hud_input(ctx, game_focused).keyboard;
        });
        keyboard
    };
    let expected = [
        UiKeyboardEvent::Copy,
        UiKeyboardEvent::Cut,
        UiKeyboardEvent::Text("é".into()),
    ];
    assert_eq!(keyboard(true), expected);
    assert!(keyboard(false).is_empty());
}

#[test]
fn the_editor_keeps_whether_the_game_is_muted() {
    #[derive(Default)]
    struct Storage(std::collections::HashMap<String, String>);
    impl eframe::Storage for Storage {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.into(), value);
        }
        fn flush(&mut self) {}
    }
    assert!(!stored_mute(None));
    let mut storage = Storage::default();
    assert!(!stored_mute(Some(&storage)));
    for muted in [true, false] {
        store_mute(&mut storage, muted);
        assert_eq!(stored_mute(Some(&storage)), muted);
    }
}
