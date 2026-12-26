use calyx_engine::ui::gamepad::GamepadFrame;
use calyx_engine::ui::{UiInput, UiKeyboardEvent};
use egui::{pos2, vec2, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Sense};

/// One egui pass with `events` in which the panel takes the left half of the window.
/// Returns what the panel gets of them.
fn pass(ctx: &egui::Context, events: Vec<Event>) -> UiInput {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 100.0))),
        events,
        ..Default::default()
    };
    let mut seen = UiInput::default();
    let _ = ctx.run(raw, |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let left = Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0));
                let panel = ui.allocate_rect(left, Sense::click_and_drag());
                let right = Rect::from_min_size(pos2(100.0, 0.0), vec2(100.0, 100.0));
                let other = ui.allocate_rect(right, Sense::click_and_drag());
                if other.is_pointer_button_down_on() {
                    other.request_focus();
                }
                seen = super::input(&panel, GamepadFrame::default(), None, false).0;
            });
    });
    seen
}

fn button(position: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos: position,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

const INSIDE: Pos2 = pos2(50.0, 50.0);
const OUTSIDE: Pos2 = pos2(150.0, 50.0);

#[test]
fn a_panel_gets_the_pointer_over_it_and_the_rest_of_a_press_that_began_in_it() {
    let ctx = egui::Context::default();
    pass(&ctx, vec![]);
    pass(&ctx, vec![Event::PointerMoved(OUTSIDE)]);
    let input = pass(&ctx, vec![button(OUTSIDE, true)]);
    assert!(input.pointer_position.is_none() && !input.pointer_down);
    pass(&ctx, vec![button(OUTSIDE, false)]);

    pass(&ctx, vec![Event::PointerMoved(INSIDE)]);
    assert!(pass(&ctx, vec![button(INSIDE, true)]).pointer_down);
    let input = pass(&ctx, vec![Event::PointerMoved(OUTSIDE)]);
    assert!(input.pointer_down && input.pointer_position.is_some());
    let input = pass(&ctx, vec![button(OUTSIDE, false)]);
    assert!(!input.pointer_down && input.pointer_position.is_some());
    assert!(pass(&ctx, vec![]).pointer_position.is_none());
}

#[test]
fn a_panel_gets_the_keyboard_after_a_press_in_it_until_one_elsewhere() {
    let typed = |ctx: &egui::Context| pass(ctx, vec![Event::Text("a".into())]).keyboard;
    let click = |ctx: &egui::Context, position| {
        pass(ctx, vec![Event::PointerMoved(position)]);
        pass(ctx, vec![button(position, true)]);
        pass(ctx, vec![button(position, false)]);
    };
    let ctx = egui::Context::default();
    pass(&ctx, vec![]);
    assert!(typed(&ctx).is_empty());
    click(&ctx, INSIDE);
    assert_eq!(typed(&ctx), [UiKeyboardEvent::Text("a".into())]);
    click(&ctx, OUTSIDE);
    assert!(typed(&ctx).is_empty());
}
