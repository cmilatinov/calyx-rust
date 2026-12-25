use calyx_engine::test_support::TestAssets;
use calyx_engine::ui::{button, stack, Dialog, Element, Theme, UiContext, UiFrame, UiLength};
use egui::{pos2, vec2, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Sense};

use super::{element_rect, WindowHost};
use crate::app_state::tests::test_state;
use crate::ui::Screen;
use crate::EditorAppState;

/// A button at the top left and a dialog that can open over it.
#[derive(Default)]
struct Page {
    dialog_open: bool,
    clicks: usize,
    answers: usize,
}

impl Screen for Page {
    fn build(&self, _ui: &UiContext, _theme: &Theme, _state: &EditorAppState) -> Element {
        let button = |id: &str| {
            button(id)
                .id(id)
                .width(UiLength::Px(80.0))
                .height(UiLength::Px(30.0))
        };
        let dialog = Dialog::new("dialog").build().child(button("answer"));
        stack()
            .child(button("under"))
            .children(self.dialog_open.then_some(dialog))
    }

    fn update(&mut self, frame: &UiFrame, _state: &mut EditorAppState) {
        self.clicks += usize::from(frame.clicked("under"));
        self.answers += usize::from(frame.clicked("answer"));
        self.dialog_open &= !frame.close_requested("dialog");
    }
}

/// What an egui panel below the button saw of a pass.
#[derive(Debug, Default, PartialEq)]
struct Seen {
    clicked: bool,
    hovered: bool,
    pointer: bool,
    events: usize,
}

struct Test {
    ctx: egui::Context,
    host: WindowHost,
    page: Page,
    state: Box<EditorAppState>,
    _assets: TestAssets,
}

const PANEL: Rect = Rect {
    min: pos2(0.0, 40.0),
    max: pos2(400.0, 300.0),
};
const IN_PANEL: Pos2 = pos2(20.0, 280.0);
const ON_BUTTON: Pos2 = pos2(10.0, 10.0);

impl Test {
    fn new() -> Self {
        let assets = TestAssets::engine().copied();
        let root = assets.engine_root().to_path_buf();
        Self {
            ctx: egui::Context::default(),
            host: WindowHost {
                panels: vec![PANEL],
                ..Default::default()
            },
            page: Page::default(),
            state: test_state(root.parent().unwrap(), vec![root.clone()], false),
            _assets: assets,
        }
    }

    fn pass(&mut self, events: Vec<Event>) -> (UiFrame, Seen) {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
            events,
            ..Default::default()
        };
        let ctx = self.ctx.clone();
        let mut result = None;
        let _ = ctx.run(raw, |ctx| {
            let frame = self.host.show(ctx, &mut self.page, &mut self.state);
            let place = egui::UiBuilder::new()
                .layer_id(egui::LayerId::background())
                .max_rect(PANEL);
            let ui = egui::Ui::new(ctx.clone(), egui::Id::new("panel"), place);
            let panel = ui.interact(PANEL, egui::Id::new("panel button"), Sense::click());
            let (clicked, hovered) = (panel.clicked(), panel.hovered());
            let seen = ctx.input(|input| Seen {
                clicked,
                hovered,
                pointer: input.pointer.latest_pos().is_some(),
                events: input.events.len(),
            });
            self.host.end(ctx);
            result = Some((frame, seen));
        });
        result.unwrap()
    }

    /// Clicks at `position` and returns what the last pass gave.
    fn click(&mut self, position: Pos2) -> (UiFrame, Seen) {
        let button = |pressed| Event::PointerButton {
            pos: position,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.pass(vec![Event::PointerMoved(position)]);
        self.pass(vec![button(true)]);
        self.pass(vec![button(false)])
    }
}

fn escape() -> Event {
    Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn the_frame_and_the_egui_panels_each_get_the_clicks_on_them() {
    let mut test = Test::new();
    test.pass(vec![]);
    let (_, seen) = test.click(ON_BUTTON);
    assert_eq!(test.page.clicks, 1);
    assert!(!seen.clicked && !seen.hovered);
    let (_, seen) = test.click(IN_PANEL);
    assert_eq!(test.page.clicks, 1);
    assert!(seen.clicked);

    // A press on a panel does not take the keys from it, though the frame is under it.
    let field = egui::Id::new("a field in the panel");
    test.ctx.memory_mut(|memory| memory.request_focus(field));
    test.click(IN_PANEL);
    let frame = egui::Id::new("window_host_input");
    assert_ne!(test.ctx.memory(|memory| memory.focused()), Some(frame));
}

#[test]
fn a_pointer_that_moves_and_presses_in_one_pass_reaches_the_frame() {
    let mut test = Test::new();
    test.pass(vec![]);
    test.click(IN_PANEL);
    let button = |pressed| Event::PointerButton {
        pos: ON_BUTTON,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    test.pass(vec![Event::PointerMoved(ON_BUTTON), button(true)]);
    test.pass(vec![button(false)]);
    assert_eq!(test.page.clicks, 1);
}

#[test]
fn an_open_dialog_alone_gets_input_until_it_closes() {
    let mut test = Test::new();
    test.pass(vec![]);
    test.page.dialog_open = true;
    test.pass(vec![]);
    assert!(test.host.is_covered());
    let (frame, seen) = test.click(IN_PANEL);
    assert_eq!(seen, Seen::default());
    // The click outside asked to close it, which this page does.
    assert!(frame.close_requested("dialog"));

    test.page.dialog_open = true;
    test.pass(vec![]);
    let (frame, _) = test.pass(vec![]);
    let answer = element_rect(&frame, "answer").unwrap().center();
    let (_, seen) = test.click(answer);
    assert_eq!((test.page.answers, test.page.clicks), (1, 0));
    assert_eq!(seen, Seen::default());

    let (_, seen) = test.pass(vec![escape()]);
    assert_eq!(seen, Seen::default());
    assert!(!test.page.dialog_open);
    // The keys that closed it are egui's in no pass.
    test.pass(vec![]);
    assert!(!test.host.is_covered());
    assert!(test.click(IN_PANEL).1.clicked);
}
