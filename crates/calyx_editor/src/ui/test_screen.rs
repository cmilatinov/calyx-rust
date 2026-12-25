//! Runs a [`Screen`] without a window, for the tests of the panels.

use calyx_engine::test_support::TestAssets;
use calyx_engine::ui::gamepad::{GamepadButton, GamepadFrame, GamepadState};
use calyx_engine::ui::{
    column, row, standalone_ui_context, Element, ElementId, PaintCommand, Theme, UiContext,
    UiFrame, UiHost, UiInput, UiKey, UiKeyboardEvent, UiPoint, UiRect, UiSize,
};

use super::{lay_out, theme, Held, Screen};
use crate::app_state::tests::test_state;
use crate::panel::Panel;
use crate::EditorAppState;

/// The editor on a project without assets, which has its folder while the first value lives.
pub fn empty_project() -> (TestAssets, Box<EditorAppState>) {
    let mut project = TestAssets::engine();
    let file = project.added_path("none");
    let folder = dunce::canonicalize(file.parent().unwrap()).unwrap();
    let state = test_state(&folder, true);
    (project, state)
}

/// A panel with its tools over its content, as the dock shows it.
pub struct WithTools<'a>(pub &'a mut dyn Panel);

impl Screen for WithTools<'_> {
    fn prepare(&mut self, input: &mut UiInput, held: Held, state: &mut EditorAppState) {
        self.0.screen_mut().unwrap().prepare(input, held, state);
    }

    fn build(&self, ui: &UiContext, theme: &Theme, state: &EditorAppState) -> Element {
        let tools = row().children(self.0.tools(theme, state));
        let content = self.0.screen().unwrap().build(ui, theme, state);
        column().children([tools, content])
    }

    fn update(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        self.0.screen_mut().unwrap().update(frame, state);
    }
}

/// A host that a test sends frames of input to.
pub struct TestScreen {
    host: UiHost,
    context: UiContext,
    size: UiSize,
    /// Where the pointer rests between the frames with input.
    pointer: Option<UiPoint>,
}

impl TestScreen {
    pub fn new(width: f32, height: f32) -> Self {
        let size = UiSize::new(width, height);
        Self {
            host: UiHost::default(),
            context: standalone_ui_context().with_theme(&theme::theme(), size),
            size,
            pointer: None,
        }
    }

    /// One frame with `input`, after which the screen has acted.
    pub fn frame(
        &mut self,
        screen: &mut impl Screen,
        state: &mut EditorAppState,
        input: UiInput,
        held: Held,
    ) -> UiFrame {
        let viewport = UiRect::from_min_size(UiPoint::ZERO, self.size);
        let input = UiInput {
            // Everything that eases is at its end.
            delta_time: 1.0,
            ..input
        };
        let frame = lay_out(
            &mut self.host,
            &self.context,
            viewport,
            input,
            held,
            screen,
            state,
        );
        screen.update(&frame, state);
        frame
    }

    /// A frame without input that shows what the last one changed.
    pub fn show(&mut self, screen: &mut impl Screen, state: &mut EditorAppState) -> UiFrame {
        let input = UiInput {
            pointer_position: self.pointer,
            ..Default::default()
        };
        self.frame(screen, state, input.clone(), Held::default());
        self.frame(screen, state, input, Held::default())
    }

    /// Rests the pointer on the element `id`.
    pub fn hover(&mut self, screen: &mut impl Screen, state: &mut EditorAppState, id: &str) {
        self.pointer = Some(self.place(screen, state, id, 0.5));
        self.show(screen, state);
    }

    pub fn click(&mut self, screen: &mut impl Screen, state: &mut EditorAppState, id: &str) {
        self.click_with(screen, state, id, Held::default());
    }

    pub fn click_with(
        &mut self,
        screen: &mut impl Screen,
        state: &mut EditorAppState,
        id: &str,
        held: Held,
    ) {
        let at = self.place(screen, state, id, 0.5);
        for (pointer_down, double_clicked) in [(false, false), (true, false), (false, false)] {
            let input = UiInput {
                pointer_position: Some(at),
                pointer_down,
                double_clicked,
                ..Default::default()
            };
            self.frame(screen, state, input, held);
        }
    }

    pub fn double_click(&mut self, screen: &mut impl Screen, state: &mut EditorAppState, id: &str) {
        self.click(screen, state, id);
        let at = self.place(screen, state, id, 0.5);
        for (pointer_down, double_clicked) in [(true, false), (false, true)] {
            let input = UiInput {
                pointer_position: Some(at),
                pointer_down,
                double_clicked,
                ..Default::default()
            };
            self.frame(screen, state, input, Held::default());
        }
    }

    pub fn right_click(&mut self, screen: &mut impl Screen, state: &mut EditorAppState, id: &str) {
        let at = self.place(screen, state, id, 0.5);
        for secondary_down in [false, true, false] {
            let input = UiInput {
                pointer_position: Some(at),
                secondary_down,
                ..Default::default()
            };
            self.frame(screen, state, input, Held::default());
        }
    }

    /// Drags the element `from` onto `to` and lets go `down` its height, from 0 to 1.
    pub fn drag(
        &mut self,
        screen: &mut impl Screen,
        state: &mut EditorAppState,
        from: &str,
        to: &str,
        down: f32,
    ) {
        let start = self.place(screen, state, from, 0.5);
        let end = self.place(screen, state, to, down);
        for (at, pointer_down) in [
            (start, false),
            (start, true),
            (end, true),
            (end, true),
            (end, false),
        ] {
            let input = UiInput {
                pointer_position: Some(at),
                pointer_down,
                ..Default::default()
            };
            self.frame(screen, state, input, Held::default());
        }
    }

    pub fn key(&mut self, screen: &mut impl Screen, state: &mut EditorAppState, key: UiKey) {
        self.keyboard(screen, state, UiKeyboardEvent::Key(key), Held::default());
    }

    pub fn keyboard(
        &mut self,
        screen: &mut impl Screen,
        state: &mut EditorAppState,
        event: UiKeyboardEvent,
        held: Held,
    ) {
        let input = UiInput {
            keyboard: vec![event],
            ..Default::default()
        };
        self.frame(screen, state, input, held);
        // Focus that the screen asked for moves with the next frame.
        self.show(screen, state);
    }

    /// Types `text` into the field `id`.
    pub fn type_into(
        &mut self,
        screen: &mut impl Screen,
        state: &mut EditorAppState,
        id: &str,
        text: &str,
    ) {
        self.click(screen, state, id);
        let event = UiKeyboardEvent::Text(text.to_owned());
        self.keyboard(screen, state, event, Held::default());
    }

    /// Presses `button` of a gamepad and lets it go.
    pub fn press(
        &mut self,
        screen: &mut impl Screen,
        state: &mut EditorAppState,
        button: GamepadButton,
        held: Held,
    ) {
        let mut gamepad = GamepadFrame::default();
        for is_down in [true, false] {
            let mut buttons = GamepadState::default();
            buttons.set_button(button, is_down);
            gamepad.advance(buttons);
            let input = UiInput {
                gamepad,
                ..Default::default()
            };
            self.frame(screen, state, input, held);
        }
        self.show(screen, state);
    }

    /// The point in the middle of the element `id`, `down` its height.
    fn place(
        &mut self,
        screen: &mut impl Screen,
        state: &mut EditorAppState,
        id: &str,
        down: f32,
    ) -> UiPoint {
        let frame = self.show(screen, state);
        let rect = rect(&frame, id).unwrap_or_else(|| panic!("there is no element {id}"));
        UiPoint::new(rect.center().x, rect.min.y + down * rect.height())
    }
}

pub fn rect(frame: &UiFrame, id: &str) -> Option<UiRect> {
    let node = frame.layout.find(&ElementId::new(id))?;
    Some(node.rect)
}

/// The texts that `frame` paints, in order.
pub fn texts(frame: &UiFrame) -> Vec<&str> {
    fn text(command: &PaintCommand) -> Option<&str> {
        match command {
            PaintCommand::Text(text) => Some(text.text.as_str()),
            _ => None,
        }
    }
    frame.paint_commands.iter().filter_map(text).collect()
}

/// The texts in the element `id`.
pub fn texts_in<'a>(frame: &'a UiFrame, id: &str) -> Vec<&'a str> {
    let area = rect(frame, id).unwrap_or_else(|| panic!("there is no element {id}"));
    let text = |command: &'a PaintCommand| match command {
        PaintCommand::Text(text) if area.contains(text.position) => Some(text.text.as_str()),
        _ => None,
    };
    frame.paint_commands.iter().filter_map(text).collect()
}
