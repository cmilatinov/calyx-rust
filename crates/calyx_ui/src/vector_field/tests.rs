use crate::tests::hud::{painted_text, pointer, rect, shown_text, Hud};
use crate::*;

fn hud() -> Hud {
    Hud::new(Theme::default(), UiSize::new(400.0, 300.0))
}

fn position(values: [f64; 3]) -> Element {
    VectorField::new("position", &values)
        .step(0.5)
        .build(&Theme::default())
        .width(UiLength::Px(320.0))
        .height(UiLength::Px(28.0))
}

#[test]
fn each_part_has_its_letter_in_the_color_of_its_axis() {
    let frame = hud().frame(&position([1.0, 2.0, 3.0]), UiInput::default());
    let theme = Theme::default();
    for (index, letter) in ["X", "Y", "Z"].into_iter().enumerate() {
        assert_eq!(painted_text(&frame, letter).color, theme.axes[index]);
    }
    let [x, y, z] = ["x", "y", "z"].map(|axis| rect(&frame, &format!("position-{axis}")));
    assert!((x.width() - z.width()).abs() < 0.01);
    assert!((y.min.x - x.max.x - theme.spacing.xs).abs() < 0.01);
}

#[test]
fn only_the_mixed_parts_show_a_dash() {
    let root = VectorField::new("position", &[1.0, 2.0, 3.0])
        .min_decimals(1)
        .mixed([false, true])
        .build(&Theme::default())
        .height(UiLength::Px(28.0));
    let frame = hud().frame(&root, UiInput::default());
    let shown = ["x", "y", "z"].map(|axis| shown_text(&frame, &format!("position-{axis}")));
    assert_eq!(shown, ["1.0", "-", "3.0"]);
}

#[test]
fn a_drag_reports_the_whole_vector_and_its_end() {
    let mut hud = hud();
    let root = position([1.0, 2.0, 3.0]);
    hud.point(&root, 160.0, 14.0, true);
    let moved = hud.frame(&root, pointer(167.0, 14.0, true));
    let values = moved.vector("position", [1.0, 2.0, 3.0]);
    assert_eq!(values, Some([1.0, 4.0, 3.0]));
    assert!(!moved.edit_ended("position"));
    let root = position([1.0, 4.0, 3.0]);
    let released = hud.frame(&root, pointer(167.0, 14.0, false));
    assert_eq!(released.vector("position", [1.0, 4.0, 3.0]), None);
    assert!(released.edit_ended("position"));
    let events = released.hud_events();
    assert!(events.edit_ended(&"position".into()));
}
