use crate::ui::tests::{pointer, viewport};
use crate::ui::*;

#[test]
fn hit_testing_skips_pass_through_nodes_and_clicks_underlying_element() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let under = ui
        .button("under")
        .id(&mut ui, "under")
        .width(&mut ui, UiLength::Px(100.0))
        .height(&mut ui, UiLength::Px(40.0));
    let overlay = ui
        .container()
        .id(&mut ui, "overlay")
        .width(&mut ui, UiLength::Px(100.0))
        .height(&mut ui, UiLength::Px(40.0))
        .pointer_events(&mut ui, PointerEvents::None);
    let root = ui
        .stack()
        .id(&mut ui, "root")
        .child(&mut ui, under)
        .child(&mut ui, overlay);

    runtime.frame(
        &ui,
        root,
        viewport(120.0, 60.0),
        pointer(20.0, 20.0, true),
        &theme,
    );
    let frame = runtime.frame(
        &ui,
        root,
        viewport(120.0, 60.0),
        pointer(20.0, 20.0, false),
        &theme,
    );

    assert!(frame.clicked("under"));
    assert!(!frame.clicked("overlay"));
    assert!(frame.hovered("under"));
    assert!(frame.hovered("overlay"));
}

#[test]
fn hover_passes_through_overlapping_elements_while_click_targets_frontmost() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let back_hover = UiColor::rgba(20, 80, 160, 255);
    let front_hover = UiColor::rgba(200, 80, 20, 255);
    let back = ui
        .button("Back")
        .id(&mut ui, "back")
        .width(&mut ui, UiLength::Px(100.0))
        .height(&mut ui, UiLength::Px(40.0))
        .hover_style(&mut ui, StylePatch::default().background(back_hover));
    let front = ui
        .button("Front")
        .id(&mut ui, "front")
        .width(&mut ui, UiLength::Px(100.0))
        .height(&mut ui, UiLength::Px(40.0))
        .hover_style(&mut ui, StylePatch::default().background(front_hover));
    let root = ui
        .stack()
        .id(&mut ui, "root")
        .child(&mut ui, back)
        .child(&mut ui, front);

    let hover = runtime.frame(
        &ui,
        root,
        viewport(120.0, 60.0),
        pointer(20.0, 20.0, false),
        &theme,
    );

    assert!(hover.hovered("back"));
    assert!(hover.hovered("front"));
    assert_eq!(
        hover
            .layout
            .find(&ElementId::from("back"))
            .unwrap()
            .style
            .background,
        back_hover
    );
    assert_eq!(
        hover
            .layout
            .find(&ElementId::from("front"))
            .unwrap()
            .style
            .background,
        front_hover
    );

    runtime.frame(
        &ui,
        root,
        viewport(120.0, 60.0),
        pointer(20.0, 20.0, true),
        &theme,
    );
    let click = runtime.frame(
        &ui,
        root,
        viewport(120.0, 60.0),
        pointer(20.0, 20.0, false),
        &theme,
    );

    assert!(click.clicked("front"));
    assert!(!click.clicked("back"));
}

#[test]
fn passive_overlay_with_passive_children_does_not_consume_pointer() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let label = ui
        .text("FPS")
        .id(&mut ui, "label")
        .pointer_events(&mut ui, PointerEvents::None);
    let overlay = ui
        .container()
        .id(&mut ui, "overlay")
        .width(&mut ui, UiLength::Px(100.0))
        .height(&mut ui, UiLength::Px(40.0))
        .pointer_events(&mut ui, PointerEvents::None)
        .child(&mut ui, label);
    let root = ui
        .stack()
        .id(&mut ui, "root")
        .pointer_events(&mut ui, PointerEvents::None)
        .child(&mut ui, overlay);

    let frame = runtime.frame(
        &ui,
        root,
        viewport(120.0, 60.0),
        pointer(20.0, 20.0, false),
        &theme,
    );

    assert!(!frame.consumed_pointer);
    assert!(frame.hovered("overlay"));
    assert!(frame.hovered("label"));
}

#[test]
fn clipped_child_does_not_receive_pointer_outside_clip_rect() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let child = ui
        .button("child")
        .id(&mut ui, "child")
        .width(&mut ui, UiLength::Px(100.0))
        .height(&mut ui, UiLength::Px(40.0));
    let root = ui
        .container()
        .id(&mut ui, "root")
        .width(&mut ui, UiLength::Px(100.0))
        .height(&mut ui, UiLength::Px(40.0))
        .padding(
            &mut ui,
            EdgeInsets {
                top: 0.0,
                right: 0.0,
                bottom: 20.0,
                left: 0.0,
            },
        )
        .style(&mut ui, StylePatch::default().clip(true))
        .pointer_events(&mut ui, PointerEvents::None)
        .child(&mut ui, child);

    runtime.frame(
        &ui,
        root,
        viewport(120.0, 60.0),
        pointer(10.0, 30.0, true),
        &theme,
    );
    let frame = runtime.frame(
        &ui,
        root,
        viewport(120.0, 60.0),
        pointer(10.0, 30.0, false),
        &theme,
    );

    assert!(!frame.clicked("child"));
    assert!(!frame.hovered("child"));
    assert!(!frame.consumed_pointer);
}

#[test]
fn event_dispatch_uses_capture_target_bubble_and_can_stop_propagation() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let child = ui
        .button("child")
        .id(&mut ui, "child")
        .width(&mut ui, UiLength::Px(80.0))
        .height(&mut ui, UiLength::Px(24.0));
    let parent = ui
        .container()
        .id(&mut ui, "parent")
        .stop_propagation_on(&mut ui, PointerEventKind::PointerDown)
        .child(&mut ui, child);
    let root = ui.container().id(&mut ui, "root").child(&mut ui, parent);

    let frame = runtime.frame(
        &ui,
        root,
        viewport(120.0, 60.0),
        pointer(10.0, 10.0, true),
        &theme,
    );
    let down_events: Vec<_> = frame
        .events
        .iter()
        .filter(|event| event.kind == PointerEventKind::PointerDown)
        .map(|event| (event.element_id.as_str().to_owned(), event.phase))
        .collect();

    assert_eq!(
        down_events,
        vec![
            ("root".to_owned(), EventPhase::Capture),
            ("parent".to_owned(), EventPhase::Capture),
        ]
    );
}

#[test]
fn hover_pressed_click_and_drag_state_survives_across_frames_by_stable_id() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let root = ui
        .button("Launch")
        .id(&mut ui, "launch")
        .width(&mut ui, UiLength::Px(100.0))
        .height(&mut ui, UiLength::Px(32.0))
        .hover_style(
            &mut ui,
            StylePatch::default().background(UiColor::rgba(1, 2, 3, 255)),
        )
        .pressed_style(
            &mut ui,
            StylePatch::default().background(UiColor::rgba(4, 5, 6, 255)),
        );

    let hover = runtime.frame(
        &ui,
        root,
        viewport(200.0, 100.0),
        pointer(10.0, 10.0, false),
        &theme,
    );
    assert!(hover.hovered("launch"));
    assert_eq!(
        hover
            .layout
            .find(&ElementId::from("launch"))
            .unwrap()
            .style
            .background,
        UiColor::rgba(1, 2, 3, 255)
    );

    let pressed = runtime.frame(
        &ui,
        root,
        viewport(200.0, 100.0),
        pointer(10.0, 10.0, true),
        &theme,
    );
    assert!(pressed.response("launch").pressed);
    assert_eq!(
        pressed
            .layout
            .find(&ElementId::from("launch"))
            .unwrap()
            .style
            .background,
        UiColor::rgba(4, 5, 6, 255)
    );

    let dragged = runtime.frame(
        &ui,
        root,
        viewport(200.0, 100.0),
        pointer(20.0, 10.0, true),
        &theme,
    );
    assert!(dragged.response("launch").dragged);

    let clicked = runtime.frame(
        &ui,
        root,
        viewport(200.0, 100.0),
        pointer(20.0, 10.0, false),
        &theme,
    );
    assert!(clicked.clicked("launch"));
}

#[test]
fn captured_drag_consumes_pointer_until_release_even_outside_target() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let mut ui = UiArena::default();
    let root = ui
        .button("Drag")
        .id(&mut ui, "drag")
        .width(&mut ui, UiLength::Px(100.0))
        .height(&mut ui, UiLength::Px(32.0));

    let pressed = runtime.frame(
        &ui,
        root,
        viewport(200.0, 100.0),
        pointer(10.0, 10.0, true),
        &theme,
    );
    assert!(pressed.consumed_pointer);

    let dragged_outside = runtime.frame(
        &ui,
        root,
        viewport(200.0, 100.0),
        pointer(150.0, 10.0, true),
        &theme,
    );
    assert!(dragged_outside.response("drag").dragged);
    assert!(dragged_outside.consumed_pointer);

    let released_outside = runtime.frame(
        &ui,
        root,
        viewport(200.0, 100.0),
        pointer(150.0, 10.0, false),
        &theme,
    );
    assert!(!released_outside.clicked("drag"));
    assert!(released_outside.consumed_pointer);

    let next_frame = runtime.frame(
        &ui,
        root,
        viewport(200.0, 100.0),
        pointer(150.0, 10.0, false),
        &theme,
    );
    assert!(!next_frame.consumed_pointer);
}
