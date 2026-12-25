//! A HUD that a test sends frames of input to.

use crate::*;

pub(crate) struct Hud {
    pub(crate) runtime: UiRuntime,
    pub(crate) theme: Theme,
    pub(crate) view: UiSize,
}

impl Hud {
    pub(crate) fn new(theme: Theme, view: UiSize) -> Self {
        Self {
            runtime: UiRuntime::default(),
            theme,
            view,
        }
    }

    pub(crate) fn frame(&mut self, root: &Element, input: UiInput) -> UiFrame {
        let view = UiRect::from_min_size(UiPoint::ZERO, self.view);
        let ui = UiContext::default();
        self.runtime.frame(root, &ui, view, input, &self.theme)
    }

    /// A frame of the UI that `build` makes with what the runtime keeps for it.
    pub(crate) fn build_frame(
        &mut self,
        input: UiInput,
        build: impl FnMut(&UiContext) -> Element,
    ) -> UiFrame {
        let view = UiRect::from_min_size(UiPoint::ZERO, self.view);
        let ui = UiContext::default().with_theme(&self.theme, self.view);
        self.runtime
            .build_frame(&ui, view, input, &self.theme, build)
    }

    /// The frame after the pointer moved to `x`, `y`, and pressed when `down`.
    pub(crate) fn point(&mut self, root: &Element, x: f32, y: f32, down: bool) -> UiFrame {
        let input = |pointer_down| UiInput {
            pointer_position: Some(UiPoint::new(x, y)),
            pointer_down,
            ..Default::default()
        };
        self.frame(root, input(false));
        self.frame(root, input(down))
    }

    pub(crate) fn click(&mut self, root: &Element, x: f32, y: f32) -> UiFrame {
        self.point(root, x, y, true);
        let input = UiInput {
            pointer_position: Some(UiPoint::new(x, y)),
            ..Default::default()
        };
        self.frame(root, input)
    }
}

pub(crate) fn pointer(x: f32, y: f32, down: bool) -> UiInput {
    UiInput {
        pointer_position: Some(UiPoint::new(x, y)),
        pointer_down: down,
        ..Default::default()
    }
}

pub(crate) fn key(key: UiKey) -> UiInput {
    keyboard([UiKeyboardEvent::Key(key)])
}

pub(crate) fn typed(text: &str) -> UiInput {
    keyboard([UiKeyboardEvent::Text(text.to_owned())])
}

fn keyboard(events: impl Into<Vec<UiKeyboardEvent>>) -> UiInput {
    UiInput {
        keyboard: events.into(),
        ..Default::default()
    }
}

pub(crate) fn focus(id: &str) -> UiInput {
    UiInput {
        focus_request: Some(FocusRequest::Focus(id.into())),
        ..Default::default()
    }
}

/// The rectangle of the element `id` in the frame.
pub(crate) fn rect(frame: &UiFrame, id: &str) -> UiRect {
    frame.layout.find(&id.into()).unwrap().rect
}

/// The text the frame paints that says `value`.
pub(crate) fn painted_text<'a>(frame: &'a UiFrame, value: &str) -> &'a PaintText {
    let texts = frame
        .paint_commands
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Text(text) => Some(text),
            _ => None,
        });
    texts.into_iter().find(|text| text.text == value).unwrap()
}

/// The style of the element `id` in the frame.
pub(crate) fn style<'a>(frame: &'a UiFrame, id: &str) -> &'a Style {
    &frame.layout.find(&id.into()).unwrap().style
}

/// The text in the text field `id` in the frame.
pub(crate) fn shown_text(frame: &UiFrame, id: &str) -> String {
    let field = rect(frame, id);
    let fields = frame
        .paint_commands
        .iter()
        .filter_map(|command| match command {
            PaintCommand::TextField(text) => Some(text),
            _ => None,
        });
    let mut inside = fields.filter(|text| {
        let rect = text.rect;
        rect.min.x >= field.min.x && rect.max.x <= field.max.x && rect.min.y >= field.min.y
    });
    inside.next().unwrap().text.clone()
}
