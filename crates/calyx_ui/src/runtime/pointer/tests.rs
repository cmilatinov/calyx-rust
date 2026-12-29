use crate::tests::hud::{rect, Hud};
use crate::tests::{pointer, viewport};
use crate::*;

#[test]
fn hit_testing_skips_pass_through_nodes_and_clicks_underlying_element() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let under = button("under")
        .id("under")
        .width(UiLength::Px(100.0))
        .height(UiLength::Px(40.0));
    let overlay = container()
        .id("overlay")
        .width(UiLength::Px(100.0))
        .height(UiLength::Px(40.0))
        .pointer_events(PointerEvents::None);
    let root = stack().id("root").child(under).child(overlay);

    runtime.frame(
        &root,
        &UiContext::default(),
        viewport(120.0, 60.0),
        pointer(20.0, 20.0, true),
        &theme,
    );
    let frame = runtime.frame(
        &root,
        &UiContext::default(),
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
    let back_hover = UiColor::rgba(20, 80, 160, 255);
    let front_hover = UiColor::rgba(200, 80, 20, 255);
    let back = button("Back")
        .id("back")
        .width(UiLength::Px(100.0))
        .height(UiLength::Px(40.0))
        .hover_style(StylePatch::default().background(back_hover));
    let front = button("Front")
        .id("front")
        .width(UiLength::Px(100.0))
        .height(UiLength::Px(40.0))
        .hover_style(StylePatch::default().background(front_hover));
    let root = stack().id("root").child(back).child(front);

    let hover = runtime.frame(
        &root,
        &UiContext::default(),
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
        &root,
        &UiContext::default(),
        viewport(120.0, 60.0),
        pointer(20.0, 20.0, true),
        &theme,
    );
    let click = runtime.frame(
        &root,
        &UiContext::default(),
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
    let label = text("FPS")
        .id("label")
        .width(UiLength::Fill)
        .height(UiLength::Fill)
        .pointer_events(PointerEvents::None);
    let overlay = container()
        .id("overlay")
        .width(UiLength::Px(100.0))
        .height(UiLength::Px(40.0))
        .pointer_events(PointerEvents::None)
        .child(label);
    let root = stack()
        .id("root")
        .pointer_events(PointerEvents::None)
        .child(overlay);

    let frame = runtime.frame(
        &root,
        &UiContext::default(),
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
    let child = button("child")
        .id("child")
        .width(UiLength::Px(100.0))
        .height(UiLength::Px(40.0));
    let root = container()
        .id("root")
        .width(UiLength::Px(100.0))
        .height(UiLength::Px(40.0))
        .padding(EdgeInsets {
            top: 0.0,
            right: 0.0,
            bottom: 20.0,
            left: 0.0,
        })
        .style(StylePatch::default().clip(true))
        .pointer_events(PointerEvents::None)
        .child(child);

    runtime.frame(
        &root,
        &UiContext::default(),
        viewport(120.0, 60.0),
        pointer(10.0, 30.0, true),
        &theme,
    );
    let frame = runtime.frame(
        &root,
        &UiContext::default(),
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
    let child = button("child")
        .id("child")
        .width(UiLength::Px(80.0))
        .height(UiLength::Px(24.0));
    let parent = container()
        .id("parent")
        .stop_going_down(PointerEventKind::PointerDown)
        .child(child);
    let root = container().id("root").child(parent);

    let frame = runtime.frame(
        &root,
        &UiContext::default(),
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
    let root = button("Launch")
        .id("launch")
        .width(UiLength::Px(100.0))
        .height(UiLength::Px(32.0))
        .hover_style(StylePatch::default().background(UiColor::rgba(1, 2, 3, 255)))
        .pressed_style(StylePatch::default().background(UiColor::rgba(4, 5, 6, 255)));

    let hover = runtime.frame(
        &root,
        &UiContext::default(),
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
        &root,
        &UiContext::default(),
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
        &root,
        &UiContext::default(),
        viewport(200.0, 100.0),
        pointer(20.0, 10.0, true),
        &theme,
    );
    assert!(dragged.response("launch").dragged);

    let clicked = runtime.frame(
        &root,
        &UiContext::default(),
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
    let root = button("Drag")
        .id("drag")
        .width(UiLength::Px(100.0))
        .height(UiLength::Px(32.0));

    let pressed = runtime.frame(
        &root,
        &UiContext::default(),
        viewport(200.0, 100.0),
        pointer(10.0, 10.0, true),
        &theme,
    );
    assert!(pressed.consumed_pointer);

    let dragged_outside = runtime.frame(
        &root,
        &UiContext::default(),
        viewport(200.0, 100.0),
        pointer(150.0, 10.0, true),
        &theme,
    );
    assert!(dragged_outside.response("drag").dragged);
    assert!(dragged_outside.consumed_pointer);

    let released_outside = runtime.frame(
        &root,
        &UiContext::default(),
        viewport(200.0, 100.0),
        pointer(150.0, 10.0, false),
        &theme,
    );
    assert!(!released_outside.clicked("drag"));
    assert!(released_outside.consumed_pointer);

    let next_frame = runtime.frame(
        &root,
        &UiContext::default(),
        viewport(200.0, 100.0),
        pointer(150.0, 10.0, false),
        &theme,
    );
    assert!(!next_frame.consumed_pointer);
}

#[test]
fn a_press_on_nothing_drags_nothing_it_is_moved_over() {
    let root = container().child(
        button("one")
            .id("one")
            .width(UiLength::Px(60.0))
            .height(UiLength::Px(20.0)),
    );
    let mut runtime = UiRuntime::default();
    let mut frame = |x: f32, down: bool| {
        let (ui, theme) = (UiContext::default(), Theme::default());
        let input = pointer(x, 10.0, down);
        runtime.frame(&root, &ui, viewport(200.0, 60.0), input, &theme)
    };
    frame(150.0, false);
    frame(150.0, true);
    let moved = frame(30.0, true);
    let drags = |event: &UiEventRecord| {
        matches!(
            event.kind,
            PointerEventKind::DragStart | PointerEventKind::Drag
        )
    };
    assert!(!moved.response("one").dragged);
    assert!(!moved.events.iter().any(drags));
}

#[test]
fn a_right_click_travels_as_a_click_does_and_leaves_the_rest_alone() {
    let inner = button("inner")
        .id("inner")
        .stop_going_up(PointerEventKind::Click);
    let root = column().id("outer").children([
        inner,
        button("off").id("off").disabled(true),
        TextField::new("field", "").build(),
    ]);
    let mut hud = Hud::new(Theme::default(), UiSize::new(400.0, 300.0));
    let first = hud.frame(&root, UiInput::default());
    let mut right_click = |id: &str, release_on: &str| {
        let input = |id: &str, secondary_down| UiInput {
            pointer_position: Some(rect(&first, id).center()),
            secondary_down,
            ..Default::default()
        };
        hud.frame(&root, input(id, false));
        let pressed = hud.frame(&root, input(id, true));
        assert_eq!(pressed.focused(), None);
        hud.frame(&root, input(release_on, false))
    };
    let clicked = right_click("inner", "inner");
    let at = rect(&first, "inner").center();
    assert_eq!(clicked.right_clicked("inner"), Some(at));
    assert_eq!(clicked.right_clicked("outer"), None);
    assert_eq!(clicked.clicked_ids().count(), 0);
    let hud_events = clicked.hud_events();
    assert_eq!(hud_events.right_clicked, Some(("inner".into(), at)));
    let events: Vec<_> = clicked
        .events
        .iter()
        .map(|event| (event.element_id.as_str(), event.kind, event.phase))
        .collect();
    let kind = PointerEventKind::RightClick;
    assert_eq!(
        events,
        [
            ("outer", kind, EventPhase::Capture),
            ("inner", kind, EventPhase::Target),
            ("outer", kind, EventPhase::Bubble),
        ]
    );
    for (id, release_on) in [("inner", "field"), ("off", "off")] {
        let frame = right_click(id, release_on);
        assert_eq!(frame.hud_events().right_clicked, None);
    }
}

#[test]
fn a_double_click_is_reported_on_the_element_it_ends_on_with_the_place_of_the_pointer() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let root = button("One")
        .id("one")
        .width(UiLength::Px(100.0))
        .height(UiLength::Px(40.0));
    let mut frame = |x, pointer_down, double_clicked| {
        let input = UiInput {
            double_clicked,
            ..pointer(x, 20.0, pointer_down)
        };
        let ui = UiContext::default();
        runtime.frame(&root, &ui, viewport(220.0, 60.0), input, &theme)
    };

    frame(20.0, true, false);
    let first = frame(20.0, false, false);
    assert!(first.clicked("one") && !first.double_clicked("one"));
    frame(20.0, true, false);
    let second = frame(20.0, false, true);
    assert!(second.clicked("one") && second.double_clicked("one"));
    assert_eq!(second.pointer, Some(UiPoint::new(20.0, 20.0)));

    frame(20.0, true, false);
    let outside = frame(200.0, false, true);
    assert!(!outside.double_clicked("one"));
    assert_eq!(outside.pointer, Some(UiPoint::new(200.0, 20.0)));
}

#[test]
fn a_press_is_no_click_when_the_window_loses_the_focus() {
    let theme = Theme::default();
    let mut runtime = UiRuntime::default();
    let size = |element: Element| {
        element
            .width(UiLength::Px(100.0))
            .height(UiLength::Px(40.0))
    };
    let root = size(button("Quit")).id("quit");
    let mut frame = |input: UiInput| {
        let view = viewport(120.0, 60.0);
        runtime.frame(&root, &UiContext::default(), view, input, &theme)
    };
    let cancelled = |input: UiInput| UiInput {
        pointer_cancelled: true,
        ..input
    };
    let right = |secondary_down| UiInput {
        secondary_down,
        ..pointer(20.0, 20.0, false)
    };

    assert!(frame(pointer(20.0, 20.0, true)).response("quit").pressed);
    let lost = frame(cancelled(pointer(20.0, 20.0, false)));
    assert!(!lost.clicked("quit"));
    assert!(!lost.response("quit").pressed);
    frame(right(true));
    let lost = frame(cancelled(right(false)));
    assert_eq!(lost.right_clicked("quit"), None);
    // The next press is one again.
    frame(pointer(20.0, 20.0, true));
    assert!(frame(pointer(20.0, 20.0, false)).clicked("quit"));
}
