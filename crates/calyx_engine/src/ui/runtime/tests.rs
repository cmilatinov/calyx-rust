use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use crate::ui::*;

fn viewport() -> UiRect {
    UiRect::from_min_size(UiPoint::ZERO, UiSize::new(640.0, 360.0))
}

pub(super) fn key(key: UiKey) -> UiKeyboardEvent {
    UiKeyboardEvent::Key(key)
}

pub(super) fn text(text: &str) -> UiKeyboardEvent {
    UiKeyboardEvent::Text(text.to_owned())
}

fn sized(node: Element) -> Element {
    node.width(UiLength::Px(100.0)).height(UiLength::Px(40.0))
}

pub(super) fn button(id: &str) -> Element {
    sized(crate::ui::button(id).id(id))
}

/// From top to bottom, 40 points each: the button "one", a "label" that takes
/// no clicks, the button "skipped" that opted out of Tab, the text field
/// "name" and the button "last".
pub(super) fn form() -> Element {
    let one = button("one");
    let label = button("label").pointer_events(PointerEvents::None);
    let skipped = button("skipped").tab_stop(false);
    let field = sized(TextField::new("name", "Al").build());
    let last = button("last");
    column().children([one, label, skipped, field, last])
}

/// Drives a runtime over the tree `build` makes, as a host does each frame.
pub(super) struct Harness {
    runtime: UiRuntime,
    pub(super) build: fn() -> Element,
}

impl Harness {
    pub(super) fn new(build: fn() -> Element) -> Self {
        Self {
            runtime: UiRuntime::default(),
            build,
        }
    }

    pub(super) fn frame(&mut self, input: UiInput) -> UiFrame {
        let root = (self.build)();
        self.runtime.frame(
            &root,
            &UiContext::default(),
            viewport(),
            input,
            &Theme::default(),
        )
    }

    pub(super) fn keys(&mut self, keyboard: impl Into<Vec<UiKeyboardEvent>>) -> UiFrame {
        self.frame(UiInput {
            keyboard: keyboard.into(),
            ..Default::default()
        })
    }

    pub(super) fn request(
        &mut self,
        request: FocusRequest,
        keyboard: Vec<UiKeyboardEvent>,
    ) -> UiFrame {
        self.frame(UiInput {
            keyboard,
            focus_request: Some(request),
            ..Default::default()
        })
    }

    pub(super) fn focus(&mut self, id: &str) -> UiFrame {
        self.request(FocusRequest::Focus(id.into()), Vec::new())
    }

    pub(super) fn click(&mut self, x: f32, y: f32) -> UiFrame {
        let [_, _, released] = [false, true, false].map(|pointer_down| {
            self.frame(UiInput {
                pointer_position: Some(UiPoint::new(x, y)),
                pointer_down,
                ..Default::default()
            })
        });
        released
    }
}

pub(super) fn focused(frame: &UiFrame) -> Option<&str> {
    frame.focused().map(ElementId::as_str)
}

#[test]
fn a_focus_request_takes_effect_in_the_frame_the_element_appears_in() {
    let mut hud = Harness::new(column);
    hud.keys([]);
    hud.build = form;
    let frame = hud.request(
        FocusRequest::Focus("name".into()),
        vec![text("t"), key(UiKey::Enter)],
    );
    assert_eq!(focused(&frame), Some("name"));
    assert!(frame.captured_keyboard);
    // The key press that opened the field is not the field's.
    assert_eq!(frame.text("name"), Some("Al"));
    assert!(!frame.submitted("name"));
    assert_eq!(hud.keys([text("t")]).text("name"), Some("Alt"));
}

#[test]
fn a_focus_request_wins_over_the_press_of_its_frame() {
    let mut hud = Harness::new(form);
    let frame = hud.frame(UiInput {
        pointer_position: Some(UiPoint::new(500.0, 300.0)),
        pointer_down: true,
        focus_request: Some(FocusRequest::Focus("name".into())),
        ..Default::default()
    });
    assert_eq!(focused(&frame), Some("name"));
}

/// Counts how often the layout asks for its size.
struct CountedWidget(Arc<AtomicUsize>);

impl UiWidget for CountedWidget {
    fn content_size(&self, _ui: &UiContext, _style: &Style, _max: UiSize) -> UiSize {
        self.0.fetch_add(1, Ordering::Relaxed);
        UiSize::new(100.0, 40.0)
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

#[test]
fn a_frame_lays_out_again_only_when_something_changed() {
    let count = Arc::new(AtomicUsize::new(0));
    let counted = Element::new(CountedWidget(count.clone())).id("counted");
    let root = column().children([counted, button("below")]);
    let mut runtime = UiRuntime::default();
    let mut layouts = |pointer: Option<(f32, f32)>, pointer_down: bool| {
        let input = UiInput {
            pointer_position: pointer.map(|(x, y)| UiPoint::new(x, y)),
            pointer_down,
            delta_time: 0.1,
            ..Default::default()
        };
        count.store(0, Ordering::Relaxed);
        let theme = Theme::default();
        runtime.frame(&root, &UiContext::default(), viewport(), input, &theme);
        count.load(Ordering::Relaxed)
    };
    assert_eq!(layouts(None, false), 1, "nothing happens");
    assert_eq!(layouts(Some((10.0, 60.0)), false), 2, "hovers the button");
    assert_eq!(layouts(Some((10.0, 60.0)), false), 1, "rests on it");
    assert_eq!(layouts(Some((12.0, 60.0)), false), 1, "moves inside it");
    assert_eq!(layouts(Some((12.0, 60.0)), true), 2, "presses it");
    assert_eq!(layouts(Some((12.0, 60.0)), true), 1, "holds it");
    assert_eq!(layouts(Some((12.0, 60.0)), false), 2, "releases it");
    assert_eq!(layouts(None, false), 2, "leaves it");
    assert_eq!(layouts(None, false), 1, "nothing happens again");
}

/// The fill of the button, and whether a focus ring is painted.
fn painted(frame: &UiFrame) -> (UiColor, bool) {
    let mut fill = None;
    let mut ring = false;
    for command in &frame.paint_commands {
        match command {
            PaintCommand::FillRect { color, .. } => fill = Some(*color),
            PaintCommand::StrokeRect { border, .. } => ring |= border.color == RING,
            _ => {}
        }
    }
    (fill.expect("the button has a fill"), ring)
}

const RESTING: UiColor = UiColor::rgba(10, 0, 0, 255);
const HOVERED: UiColor = UiColor::rgba(20, 0, 0, 255);
const PRESSED: UiColor = UiColor::rgba(30, 0, 0, 255);
const RING: UiColor = UiColor::rgba(0, 0, 40, 255);

#[test]
fn hover_press_and_focus_are_painted_in_the_frame_that_causes_them() {
    let styled = || {
        button("one")
            .background(RESTING)
            .hover_style(StylePatch::default().background(HOVERED))
            .pressed_style(StylePatch::default().background(PRESSED))
    };
    let mut theme = Theme::default();
    theme.colors.ring = RING;
    let mut runtime = UiRuntime::default();
    let mut frame = |x: f32, pointer_down: bool, focus_request: Option<FocusRequest>| {
        let input = UiInput {
            pointer_position: Some(UiPoint::new(x, 20.0)),
            pointer_down,
            focus_request,
            ..Default::default()
        };
        painted(&runtime.frame(&styled(), &UiContext::default(), viewport(), input, &theme))
    };
    // A quiet frame before each change, as that one lays out only once.
    for _ in 0..2 {
        assert_eq!(frame(500.0, false, None), (RESTING, false));
    }
    for _ in 0..2 {
        assert_eq!(frame(50.0, false, None), (HOVERED, false));
    }
    for _ in 0..2 {
        assert_eq!(frame(50.0, true, None), (PRESSED, false));
    }
    for _ in 0..2 {
        assert_eq!(frame(50.0, false, None), (HOVERED, false));
    }
    let focus = Some(FocusRequest::Focus("one".into()));
    assert_eq!(frame(50.0, false, focus), (HOVERED, true));
    assert_eq!(frame(50.0, false, None), (HOVERED, true));
    let clear = Some(FocusRequest::Clear);
    assert_eq!(frame(50.0, false, clear), (HOVERED, false));
    assert_eq!(frame(500.0, false, None), (RESTING, false));
}

#[test]
fn every_frame_ends_with_the_layout_of_the_state_it_ends_in() {
    let lines = || (0..10).map(|_| sized(sized_box()));
    let root = column().children([
        form(),
        button("fading").transition_duration(0.1),
        ScrollArea::new("log")
            .build()
            .height(UiLength::Px(60.0))
            .children(lines()),
    ]);
    let (ui, theme) = (UiContext::default(), Theme::default());
    let view = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(640.0, 400.0));
    let mut runtime = UiRuntime::default();
    let mut check = |input: UiInput, change: &str| {
        let frame = runtime.frame(&root, &ui, view, input, &theme);
        let expected = layout_tree(&root, &ui, view, &theme, &runtime.state);
        assert!(frame.layout == expected, "{change}");
    };
    let at = |x: f32, y: f32| UiInput {
        pointer_position: Some(UiPoint::new(x, y)),
        delta_time: 0.05,
        ..Default::default()
    };
    let down = |input: UiInput| UiInput {
        pointer_down: true,
        ..input
    };
    let typed = |event: UiKeyboardEvent| UiInput {
        keyboard: vec![event],
        ..at(600.0, 390.0)
    };
    check(at(600.0, 390.0), "nothing under the pointer");
    check(at(50.0, 220.0), "a hover transition starts");
    check(at(50.0, 220.0), "it goes on");
    check(at(50.0, 220.0), "it is over");
    check(down(at(50.0, 220.0)), "a pressed transition starts");
    check(down(at(50.0, 220.0)), "it goes on");
    check(at(50.0, 220.0), "it goes back");
    check(at(600.0, 390.0), "it goes back");
    check(typed(key(UiKey::Tab)), "Tab focuses the first button");
    check(typed(key(UiKey::ShiftTab)), "focus moves to another button");
    check(typed(key(UiKey::Tab)), "and back");
    check(typed(key(UiKey::Tab)), "Tab focuses the text field");
    check(typed(text("t")), "typing");
    check(typed(key(UiKey::ArrowLeft)), "the caret moves");
    check(typed(UiKeyboardEvent::SelectAll), "a selection");
    check(typed(key(UiKey::Escape)), "focus is released");
    let wheel = UiInput {
        scroll: -30.0,
        ..at(20.0, 260.0)
    };
    check(wheel, "the wheel scrolls");
    check(at(97.0, 260.0), "the pointer lights the scrollbar");
    check(down(at(97.0, 280.0)), "it takes the scrollbar");
    check(down(at(97.0, 290.0)), "it drags the scrollbar");
    check(at(600.0, 390.0), "it lets go");
}

#[test]
fn a_moved_slider_needs_no_second_layout() {
    let (ui, theme) = (UiContext::default(), Theme::default());
    let count = Arc::new(AtomicUsize::new(0));
    let mut runtime = UiRuntime::default();
    let mut volume = 50.0;
    // How often the frame lays out, and the value the game holds after it.
    let mut frame = |input: UiInput| {
        let counted = Element::new(CountedWidget(count.clone())).id("counted");
        let slider = Slider::new("volume", volume, 0.0..=100.0).step(10.0);
        let root = column().children([counted, slider.build()]);
        count.store(0, Ordering::Relaxed);
        let frame = runtime.frame(&root, &ui, viewport(), input, &theme);
        let layouts = count.load(Ordering::Relaxed);
        let expected = layout_tree(&root, &ui, viewport(), &theme, &runtime.state);
        assert!(frame.layout == expected, "at {volume}");
        assert_eq!(
            frame.paint_commands,
            collect_paint_commands(&root, &expected)
        );
        volume = frame.slider("volume").unwrap_or(volume);
        (layouts, volume)
    };
    let at = |x: f32, pointer_down: bool| UiInput {
        pointer_position: Some(UiPoint::new(x, 50.0)),
        pointer_down,
        ..Default::default()
    };
    assert_eq!(frame(at(120.0, false)), (2, 50.0), "hovers the slider");
    assert_eq!(frame(at(120.0, true)), (2, 50.0), "takes the thumb");
    assert_eq!(frame(at(240.0, true)), (1, 100.0), "drags it");
    assert_eq!(frame(at(240.0, true)), (1, 100.0), "holds it");
    assert_eq!(frame(at(0.0, true)), (1, 0.0), "drags it back");
    assert_eq!(frame(at(0.0, false)), (2, 0.0), "lets go");
    let press = |key: UiKey| UiInput {
        keyboard: vec![UiKeyboardEvent::Key(key)],
        ..at(0.0, false)
    };
    let focus = UiInput {
        focus_request: Some(FocusRequest::Focus("volume".into())),
        ..at(0.0, false)
    };
    assert_eq!(frame(focus), (2, 0.0), "shows focus");
    assert_eq!(frame(press(UiKey::ArrowRight)), (1, 10.0), "steps up");
    assert_eq!(frame(press(UiKey::ArrowRight)), (1, 20.0), "steps up again");
    assert_eq!(frame(press(UiKey::ArrowLeft)), (1, 10.0), "steps down");
    assert_eq!(frame(at(0.0, false)), (1, 10.0), "nothing happens");
}
