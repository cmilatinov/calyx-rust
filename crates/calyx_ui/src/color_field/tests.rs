use crate::tests::hud::{painted_text, rect, Hud};
use crate::*;

fn hud() -> Hud {
    Hud::new(Theme::default(), UiSize::new(400.0, 300.0))
}

#[test]
fn the_field_shows_the_color_and_its_hex_value() {
    let color = UiColor::rgba(226, 125, 16, 255);
    let root = container().child(ColorField::new("tint", color).build());
    let mut hud = hud();
    let frame = hud.frame(&root, UiInput::default());
    painted_text(&frame, "#E27D10");
    let filled = |command: &PaintCommand| matches!(command, PaintCommand::FillRect { color: fill, .. } if *fill == color);
    assert!(frame.paint_commands.iter().any(filled));
    assert!(rect(&frame, "tint").width() > 0.0);
    assert!(hud.click(&root, 10.0, 10.0).clicked("tint"));
}

#[test]
fn a_color_that_lets_something_through_lies_over_squares() {
    let mesh = |color| {
        let frame = hud().frame(&container().child(color_swatch(color)), UiInput::default());
        let meshes = frame
            .paint_commands
            .iter()
            .filter(|command| matches!(command, PaintCommand::ColorMesh { .. }));
        meshes.count()
    };
    assert_eq!(mesh(UiColor::rgba(1, 2, 3, 255)), 0);
    assert_eq!(mesh(UiColor::rgba(1, 2, 3, 100)), 1);
}
