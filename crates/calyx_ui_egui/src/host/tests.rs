use calyx_ui::{
    button, column, image, Element, Theme, UiCursor, UiFrame, UiLength, UiPoint, UiRect, UiSize,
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
