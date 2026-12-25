use calyx_ui::{
    button, column, image, Element, FocusRequest, TextField, Theme, UiCursor, UiFrame, UiInput,
    UiLength, UiPoint, UiRect, UiSize,
};

use super::{UiHost, UiImage};
use crate::ui_context_painted_by;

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
