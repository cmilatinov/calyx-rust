use crate::ui::tests::hud::{focus, painted_text, rect, Hud};
use crate::ui::*;

const VIEW: UiSize = UiSize::new(400.0, 300.0);

fn hud() -> Hud {
    Hud::new(Theme::default(), VIEW)
}

/// The fill and the border of the box, and its rectangle.
fn painted_box(frame: &UiFrame) -> (UiColor, UiColor, UiRect) {
    match &frame.paint_commands[..] {
        [PaintCommand::FillRect { rect, color, .. }, PaintCommand::StrokeRect {
            rect: border_rect,
            border,
            ..
        }, ..] => {
            assert_eq!(rect, border_rect);
            (*color, border.color, *rect)
        }
        other => panic!("no box but {other:?}"),
    }
}

/// The color of the check mark or the dot, and the rectangle around it.
fn painted_mark(frame: &UiFrame) -> Option<(UiColor, UiRect)> {
    match &frame.paint_commands[2] {
        PaintCommand::FillTriangleMesh { points, color, .. } => {
            let mut around = UiRect {
                min: points[0],
                max: points[0],
            };
            for point in points {
                around.min.x = around.min.x.min(point.x);
                around.min.y = around.min.y.min(point.y);
                around.max.x = around.max.x.max(point.x);
                around.max.y = around.max.y.max(point.y);
            }
            Some((*color, around))
        }
        PaintCommand::FillRect { rect, color, .. } => Some((*color, *rect)),
        _ => None,
    }
}

#[test]
fn a_mark_in_the_box_shows_the_value_the_game_passes() {
    let look = Theme::default().toggle;
    for toggle in [checkbox, radio_button] {
        let off = hud().frame(&toggle("Option", false), UiInput::default());
        assert_eq!(painted_mark(&off), None);
        assert_eq!(painted_box(&off).1, look.resting.border);

        let on = hud().frame(&toggle("Option", true), UiInput::default());
        let (_, border, area) = painted_box(&on);
        let (color, mark) = painted_mark(&on).unwrap();
        assert_eq!(border, look.selected.border);
        assert_eq!(color, look.selected.border);
        assert!(area.contains(mark.min) && area.contains(mark.max));
    }
}

#[test]
fn the_look_of_each_state_colors_the_box_and_not_the_label_behind() {
    let theme = Theme::default();
    let look = theme.toggle;
    let root = checkbox("Option", false).id("option");
    let disabled = checkbox("Option", false).id("option").disabled(true);
    let mut pointed = hud();
    let frames = [
        (hud().frame(&root, UiInput::default()), look.resting),
        (pointed.point(&root, 60.0, 5.0, false), look.hovered),
        (pointed.point(&root, 60.0, 5.0, true), look.pressed),
        (hud().frame(&root, focus("option")), look.focused),
        (hud().frame(&disabled, UiInput::default()), look.disabled),
    ];
    for (frame, look) in frames {
        let (fill, border, area) = painted_box(&frame);
        assert_eq!((fill, border), (look.background, look.border));
        assert_eq!(painted_text(&frame, "Option").color, look.text);
        assert_eq!(area.width(), area.height());
        assert!(painted_text(&frame, "Option").position.x >= area.max.x + theme.spacing.md);
    }
}

#[test]
fn a_click_on_the_box_or_the_label_is_a_click_on_the_control() {
    for toggle in [checkbox, radio_button] {
        let root = toggle("A long label", false).id("option");
        let area = rect(&hud().frame(&root, UiInput::default()), "option");
        for x in [area.min.x + 5.0, area.max.x - 5.0] {
            let frame = hud().click(&root, x, 10.0);
            assert!(frame.clicked("option"));
            assert_eq!(painted_mark(&frame), None, "the game changes the value");
        }
        assert!(!hud().click(&root, area.max.x + 5.0, 10.0).clicked("option"));
    }
}

#[test]
fn without_a_label_a_toggle_is_as_large_as_its_box() {
    let frame = hud().frame(&checkbox("", true).id("option"), UiInput::default());
    let area = painted_box(&frame).2;
    assert_eq!(rect(&frame, "option"), area);
}
