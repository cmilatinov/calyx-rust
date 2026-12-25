use calyx_ui::{
    button, column, image, sized_box, Easing, Element, FocusRequest, Motion, PaintCommand, Popover,
    TextField, Theme, Transition, UiColor, UiCursor, UiFrame, UiInput, UiLength, UiPoint, UiRect,
    UiSize,
};

use super::{UiHost, UiImage};
use crate::{standalone_ui_context, ui_context_painted_by};

const ICON: egui::TextureId = egui::TextureId::User(7);

fn screen() -> Element {
    column().children([
        button("Save")
            .id("save")
            .width(UiLength::Px(80.0))
            .height(UiLength::Px(30.0)),
        image("icon")
            .width(UiLength::Px(20.0))
            .height(UiLength::Px(20.0)),
        image("icon")
            .width(UiLength::Px(20.0))
            .height(UiLength::Px(20.0)),
    ])
}

/// Shows [`screen`] in a pass that `events` came before.
fn show(
    host: &mut UiHost,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
    icon: impl FnMut(&str) -> UiImage,
) -> (UiFrame, egui::FullOutput) {
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(200.0, 100.0));
    let input = egui::RawInput {
        screen_rect: Some(rect),
        events,
        ..Default::default()
    };
    let mut shown = None;
    let mut icon = Some(icon);
    let output = ctx.run(input, |ctx| {
        let viewport = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(200.0, 100.0));
        let ui = ui_context_painted_by(ctx);
        let input = UiHost::input(ctx);
        let frame = host.frame(&screen(), &ui, viewport, input, &Theme::default());
        let painter = ctx.layer_painter(egui::LayerId::background());
        host.paint(&painter, rect, &frame, icon.take().unwrap());
        shown = Some(frame);
    });
    (shown.unwrap(), output)
}

/// How many shapes of `output` paint the icon.
fn icons(output: &egui::FullOutput) -> usize {
    let paints_icon = |shape: &&egui::epaint::ClippedShape| shape.shape.texture_id() == ICON;
    output.shapes.iter().filter(paints_icon).count()
}

#[test]
fn elements_get_the_input_of_the_egui_pass() {
    let ctx = egui::Context::default();
    let mut host = UiHost::default();
    let pointer = |pressed| {
        let pos = egui::pos2(10.0, 10.0);
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    };
    let mut clicked = |events| {
        let (frame, _) = show(&mut host, &ctx, events, |_| UiImage::Texture(ICON));
        frame.clicked("save")
    };
    assert!(!clicked(pointer(true)));
    assert!(clicked(pointer(false)));
    assert!(!clicked(Vec::new()));
}

#[test]
fn a_cursor_shows_unless_the_pass_hides_it() {
    let cursor = |before, cursor| {
        let output = egui::Context::default().run(egui::RawInput::default(), |ctx| {
            ctx.set_cursor_icon(before);
            UiHost::show_cursor(ctx, cursor);
        });
        output.platform_output.cursor_icon
    };
    use egui::CursorIcon;
    let hand = Some(UiCursor::Hand);
    assert_eq!(cursor(CursorIcon::Default, hand), CursorIcon::PointingHand);
    assert_eq!(
        cursor(CursorIcon::Crosshair, hand),
        CursorIcon::PointingHand
    );
    assert_eq!(cursor(CursorIcon::Crosshair, None), CursorIcon::Crosshair);
    assert_eq!(cursor(CursorIcon::None, hand), CursorIcon::None);
}

#[test]
fn an_image_paints_the_texture_of_its_owner_once_it_is_loaded() {
    let ctx = egui::Context::default();
    let mut host = UiHost::default();

    let (_, output) = show(&mut host, &ctx, Vec::new(), |_| UiImage::Loading);
    assert_eq!(icons(&output), 0);
    assert!(host.images_loading());

    let mut asked = Vec::new();
    let (_, output) = show(&mut host, &ctx, Vec::new(), |key| {
        asked.push(key.to_owned());
        UiImage::Texture(ICON)
    });
    assert_eq!(icons(&output), 2);
    assert!(!host.images_loading());
    assert_eq!(asked, ["icon"], "each key is looked up once a frame");
}

/// Runs a frame `gap` seconds after the last one, with a box that fades in for
/// four seconds, and returns the opacity of the box.
fn fade(host: &mut UiHost, gap: f32) -> f32 {
    let fade = Motion::new(Transition::new(4.0, Easing::Linear)).opacity(0.0);
    let root = sized_box()
        .id("box")
        .enter(fade)
        .background(UiColor::WHITE)
        .width(UiLength::Px(10.0))
        .height(UiLength::Px(10.0));
    let viewport = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(200.0, 100.0));
    let input = UiInput {
        delta_time: gap,
        ..Default::default()
    };
    let frame = host.frame(
        &root,
        &standalone_ui_context(),
        viewport,
        input,
        &Theme::default(),
    );
    match frame.paint_commands[..] {
        [PaintCommand::FillRect { color, .. }] => f32::from(color.a) / 255.0,
        _ => panic!("{:?}", frame.paint_commands),
    }
}

/// The times between frames that come in bursts, 0.01 seconds in the mean.
const BURST: [f32; 5] = [0.030, 0.002, 0.002, 0.007, 0.009];

#[test]
fn frames_that_come_in_bursts_move_animations_in_even_steps() {
    let mut host = UiHost::default();
    let mut total = 0.0;
    for (index, gap) in BURST.into_iter().cycle().take(200).enumerate() {
        let opacity = fade(&mut host, gap);
        total += host.step();
        if index >= 30 {
            assert!((host.step() - 0.01).abs() < 1e-5, "{}", host.step());
        }
        assert!((opacity - total / 4.0).abs() < 0.01, "{opacity} at {total}");
    }
    // The first frames have few others to take the mean of.
    assert!((total - 2.0).abs() < 0.1, "{total}");
}

#[test]
fn the_steps_follow_a_new_frame_rate_without_losing_time() {
    let mut host = UiHost::default();
    let mut total = 0.0;
    for gap in [[0.01; 100], [0.02; 100]].concat() {
        fade(&mut host, gap);
        total += host.step();
    }
    assert!((host.step() - 0.02).abs() < 1e-5, "{}", host.step());
    // The steps are behind by half the frames of the mean at most.
    assert!((total - 3.0).abs() < 0.16, "{total}");
}

#[test]
fn a_pause_passes_at_once_and_leaves_the_next_steps_alone() {
    let mut host = UiHost::default();
    for _ in 0..30 {
        fade(&mut host, 0.01);
    }
    let before = fade(&mut host, 0.01);
    let after = fade(&mut host, 2.0);
    assert!((after - before - 0.5).abs() < 0.01, "{before} to {after}");
    fade(&mut host, 0.01);
    assert!((host.step() - 0.01).abs() < 1e-5, "{}", host.step());
}

#[test]
fn a_ui_that_is_built_in_the_frame_moves_in_the_same_steps() {
    let mut host = UiHost::default();
    let mut other = UiHost::default();
    let viewport = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(200.0, 100.0));
    for gap in BURST.into_iter().cycle().take(40).chain([2.0, 0.01]) {
        let input = UiInput {
            delta_time: gap,
            ..Default::default()
        };
        let ui = standalone_ui_context();
        host.build_frame(&ui, viewport, input, &Theme::default(), |_| screen());
        fade(&mut other, gap);
        assert_eq!(host.step(), other.step());
    }
}

fn pressed(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn a_text_field_takes_the_undo_shortcuts_from_the_rest_of_the_window() {
    use egui::Modifiers;
    let ctx = egui::Context::default();
    let mut host = UiHost::default();
    let root = column().children([
        TextField::new("name", "Al").build(),
        button("save").id("save"),
    ]);
    let undo = pressed(egui::Key::Z, Modifiers::COMMAND);
    let redo = [
        pressed(egui::Key::Y, Modifiers::COMMAND),
        pressed(egui::Key::Z, Modifiers::COMMAND | Modifiers::SHIFT),
    ];
    let save = pressed(egui::Key::S, Modifiers::COMMAND);
    // The value of the field, and the events left for what comes after the UI.
    let mut pass = |focus: Option<&str>, events: Vec<egui::Event>| {
        let mut result = None;
        let raw = egui::RawInput {
            events,
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            let size = UiSize::new(200.0, 100.0);
            let viewport = UiRect::from_min_size(UiPoint::ZERO, size);
            let input = UiInput {
                focus_request: focus.map(|id| FocusRequest::Focus(id.into())),
                ..UiHost::input(ctx)
            };
            let ui = ui_context_painted_by(ctx);
            let frame = host.frame(&root, &ui, viewport, input, &Theme::default());
            let painter = ctx.layer_painter(egui::LayerId::background());
            host.paint(&painter, ctx.screen_rect(), &frame, |_| UiImage::Loading);
            let left = ctx.input(|input| input.events.clone());
            result = Some((frame.text("name").map(str::to_owned), left));
        });
        result.unwrap()
    };
    pass(Some("name"), Vec::new());
    pass(None, vec![egui::Event::Text("ice".into())]);
    let (value, left) = pass(None, vec![undo.clone(), save.clone()]);
    assert_eq!((value.as_deref(), left), (Some("Al"), vec![save]));
    for redo in redo {
        let (value, left) = pass(None, vec![redo]);
        assert_eq!((value.as_deref(), left), (Some("Alice"), Vec::new()));
        pass(None, vec![undo.clone()]);
    }
    pass(Some("save"), Vec::new());
    let (_, left) = pass(None, vec![undo.clone()]);
    assert_eq!(left.len(), 1);
}

#[test]
fn the_right_button_reaches_the_ui() {
    let ctx = egui::Context::default();
    let mut host = UiHost::default();
    let mut right_clicked = |pressed| {
        let pos = egui::pos2(10.0, 10.0);
        let button = egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let events = vec![egui::Event::PointerMoved(pos), button];
        let (frame, _) = show(&mut host, &ctx, events, |_| UiImage::Loading);
        assert!(!frame.clicked("save"));
        frame.right_clicked("save")
    };
    assert_eq!(right_clicked(true), None);
    assert_eq!(right_clicked(false), Some(UiPoint::new(10.0, 10.0)));
}

#[test]
fn popovers_paint_on_their_own_layer() {
    let ctx = egui::Context::default();
    let mut host = UiHost::default();
    let over = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("over"));
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(200.0, 100.0));
    let mut painted = [0, 0];
    for _ in 0..2 {
        let input = egui::RawInput {
            screen_rect: Some(rect),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            let icon = || {
                let side = UiLength::Px(20.0);
                image("icon").width(side).height(side)
            };
            let popover = Popover::new("list").build().children([icon(), icon()]);
            let ui = screen().child(button("More").id("more").child(popover));
            let viewport = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(200.0, 100.0));
            let frame = host.frame(
                &ui,
                &ui_context_painted_by(ctx),
                viewport,
                UiInput::default(),
                &Theme::default(),
            );
            let under = ctx.layer_painter(egui::LayerId::background());
            host.paint_in_layers(&under, &ctx.layer_painter(over), rect, &frame, |_| {
                UiImage::Texture(ICON)
            });
            painted = [egui::LayerId::background(), over].map(|layer| {
                ctx.graphics(|graphics| {
                    let shapes = graphics
                        .get(layer)
                        .into_iter()
                        .flat_map(|list| list.all_entries());
                    shapes
                        .filter(|shape| shape.shape.texture_id() == ICON)
                        .count()
                })
            });
        });
    }
    assert_eq!(painted, [2, 2]);
}
