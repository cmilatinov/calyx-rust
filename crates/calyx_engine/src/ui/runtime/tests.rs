use crate::ui::*;

fn viewport() -> UiRect {
    UiRect::from_min_size(UiPoint::ZERO, UiSize::new(640.0, 360.0))
}

pub(in crate::ui) fn key(key: UiKey) -> UiKeyboardEvent {
    UiKeyboardEvent::Key(key)
}

pub(in crate::ui) fn text(text: &str) -> UiKeyboardEvent {
    UiKeyboardEvent::Text(text.to_owned())
}

fn sized(node: Element) -> Element {
    node.width(UiLength::Px(100.0)).height(UiLength::Px(40.0))
}

pub(in crate::ui) fn button(id: &str) -> Element {
    sized(crate::ui::button(id).id(id))
}

/// From top to bottom, 40 points each: the button "one", a "label" that takes
/// no clicks, the button "skipped" that opted out of Tab, the text field
/// "name" and the button "last".
pub(in crate::ui) fn form() -> Element {
    let one = button("one");
    let label = button("label").pointer_events(PointerEvents::None);
    let skipped = button("skipped").tab_stop(false);
    let field = sized(TextField::new("name", "Al").build());
    let last = button("last");
    column().children([one, label, skipped, field, last])
}

/// Drives a runtime over the tree `build` makes, as a host does each frame.
pub(in crate::ui) struct Harness {
    runtime: UiRuntime,
    pub(in crate::ui) build: fn() -> Element,
}

impl Harness {
    pub(in crate::ui) fn new(build: fn() -> Element) -> Self {
        Self {
            runtime: UiRuntime::default(),
            build,
        }
    }

    pub(in crate::ui) fn frame(&mut self, input: UiInput) -> UiFrame {
        let root = (self.build)();
        self.runtime.frame(
            &root,
            &UiContext::default(),
            viewport(),
            input,
            &Theme::default(),
        )
    }

    pub(in crate::ui) fn keys(&mut self, keyboard: impl Into<Vec<UiKeyboardEvent>>) -> UiFrame {
        self.frame(UiInput {
            keyboard: keyboard.into(),
            ..Default::default()
        })
    }

    pub(in crate::ui) fn request(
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

    pub(in crate::ui) fn focus(&mut self, id: &str) -> UiFrame {
        self.request(FocusRequest::Focus(id.into()), Vec::new())
    }

    pub(in crate::ui) fn click(&mut self, x: f32, y: f32) -> UiFrame {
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

pub(in crate::ui) fn focused(frame: &UiFrame) -> Option<&str> {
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
