use crate::ui::tests::{no_pointer, pointer_dt, viewport};
use crate::ui::*;

#[test]
fn state_style_transitions_blend_in_and_out_over_time() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let base = UiColor::rgba(10, 20, 30, 255);
    let hover = UiColor::rgba(110, 120, 130, 255);
    let target_transform = UiTransform::tilt_degrees(0.0, 12.0);
    let root = ui
        .container()
        .id(&mut ui, "panel")
        .background(&mut ui, base)
        .transition_duration(&mut ui, 0.1)
        .width(&mut ui, UiLength::Px(100.0))
        .height(&mut ui, UiLength::Px(50.0))
        .hover_style(
            &mut ui,
            StylePatch::default()
                .background(hover)
                .transform(target_transform),
        );

    let entering = runtime.frame(
        &ui,
        root,
        viewport(200.0, 100.0),
        pointer_dt(10.0, 10.0, false, 0.05),
        &theme,
    );
    let entering_style = &entering
        .layout
        .find(&ElementId::from("panel"))
        .unwrap()
        .style;
    assert!(entering_style.background.r > base.r);
    assert!(entering_style.background.r < hover.r);
    assert!(entering_style.transform.rotate_y > 0.0);
    assert!(entering_style.transform.rotate_y < target_transform.rotate_y);

    let entered = runtime.frame(
        &ui,
        root,
        viewport(200.0, 100.0),
        pointer_dt(10.0, 10.0, false, 0.05),
        &theme,
    );
    let entered_style = &entered
        .layout
        .find(&ElementId::from("panel"))
        .unwrap()
        .style;
    assert_eq!(entered_style.background, hover);
    assert!((entered_style.transform.rotate_y - target_transform.rotate_y).abs() < 0.001);

    let leaving = runtime.frame(&ui, root, viewport(200.0, 100.0), no_pointer(0.05), &theme);
    let leaving_style = &leaving
        .layout
        .find(&ElementId::from("panel"))
        .unwrap()
        .style;
    assert!(leaving_style.background.r > base.r);
    assert!(leaving_style.background.r < hover.r);
    assert!(leaving_style.transform.rotate_y > 0.0);
    assert!(leaving_style.transform.rotate_y < target_transform.rotate_y);
}
