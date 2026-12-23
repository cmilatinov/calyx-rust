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

fn sized(ui: &mut UiArena, node: UiNodeHandle) -> UiNodeHandle {
    node.width(ui, UiLength::Px(100.0))
        .height(ui, UiLength::Px(40.0))
}

pub(super) fn button(ui: &mut UiArena, id: &str) -> UiNodeHandle {
    let button = ui.button(id).id(ui, id);
    sized(ui, button)
}

/// From top to bottom, 40 points each: the button "one", a "label" that takes
/// no clicks, the button "skipped" that opted out of Tab, the text field
/// "name" and the button "last".
pub(super) fn form(ui: &mut UiArena) -> UiNodeHandle {
    let one = button(ui, "one");
    let label = button(ui, "label").pointer_events(ui, PointerEvents::None);
    let skipped = button(ui, "skipped").tab_stop(ui, false);
    let field = ui.text_field("name", "Al");
    let field = sized(ui, field);
    let last = button(ui, "last");
    ui.column().children(ui, [one, label, skipped, field, last])
}

/// Drives a runtime over the tree `build` makes, as a host does each frame.
pub(super) struct Harness {
    runtime: UiRuntime,
    pub(super) build: fn(&mut UiArena) -> UiNodeHandle,
}

impl Harness {
    pub(super) fn new(build: fn(&mut UiArena) -> UiNodeHandle) -> Self {
        Self {
            runtime: UiRuntime::default(),
            build,
        }
    }

    pub(super) fn frame(&mut self, input: UiInput) -> UiFrame {
        let mut arena = UiArena::default();
        let root = (self.build)(&mut arena);
        self.runtime
            .frame(&arena, root, viewport(), input, &Theme::default())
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
    let mut hud = Harness::new(|ui| ui.column());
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
