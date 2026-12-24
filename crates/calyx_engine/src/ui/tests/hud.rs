//! A HUD that a test sends frames of input to.

use crate::ui::*;

pub(in crate::ui) struct Hud {
    pub(in crate::ui) runtime: UiRuntime,
    pub(in crate::ui) theme: Theme,
    pub(in crate::ui) view: UiSize,
}

impl Hud {
    pub(in crate::ui) fn new(theme: Theme, view: UiSize) -> Self {
        Self {
            runtime: UiRuntime::default(),
            theme,
            view,
        }
    }

    pub(in crate::ui) fn frame(&mut self, root: &Element, input: UiInput) -> UiFrame {
        let view = UiRect::from_min_size(UiPoint::ZERO, self.view);
        let ui = UiContext::default();
        self.runtime.frame(root, &ui, view, input, &self.theme)
    }

    /// The frame after the pointer moved to `x`, `y`, and pressed when `down`.
    pub(in crate::ui) fn point(&mut self, root: &Element, x: f32, y: f32, down: bool) -> UiFrame {
        let input = |pointer_down| UiInput {
            pointer_position: Some(UiPoint::new(x, y)),
            pointer_down,
            ..Default::default()
        };
        self.frame(root, input(false));
        self.frame(root, input(down))
    }

    pub(in crate::ui) fn click(&mut self, root: &Element, x: f32, y: f32) -> UiFrame {
        self.point(root, x, y, true);
        let input = UiInput {
            pointer_position: Some(UiPoint::new(x, y)),
            ..Default::default()
        };
        self.frame(root, input)
    }
}

pub(in crate::ui) fn focus(id: &str) -> UiInput {
    UiInput {
        focus_request: Some(FocusRequest::Focus(id.into())),
        ..Default::default()
    }
}

/// The rectangle of the element `id` in the frame.
pub(in crate::ui) fn rect(frame: &UiFrame, id: &str) -> UiRect {
    frame.layout.find(&id.into()).unwrap().rect
}

/// The text the frame paints that says `value`.
pub(in crate::ui) fn painted_text<'a>(frame: &'a UiFrame, value: &str) -> &'a PaintText {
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
pub(in crate::ui) fn style<'a>(frame: &'a UiFrame, id: &str) -> &'a Style {
    &frame.layout.find(&id.into()).unwrap().style
}
