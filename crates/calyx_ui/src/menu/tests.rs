use crate::gamepad::{GamepadButton, GamepadFrame, GamepadState};
use crate::runtime::tests::{focused, key};
use crate::tests::hud::{focus, painted_text, rect, style, Hud};
use crate::*;

const VIEW: UiSize = UiSize::new(600.0, 400.0);

fn hud() -> Hud {
    Hud::new(Theme::default(), VIEW)
}

/// A button "scene" with a menu, when it is open: "save", a disabled "undo", a
/// separator, "grid" which is on, and "recent" with a submenu of "a" and "more",
/// which has one of its own with "b".
fn root(open: bool) -> Element {
    let more = MenuItem::new("more", "More").submenu([MenuItem::new("b", "B")]);
    let menu = Menu::new("menu").items([
        MenuItem::new("save", "Save").shortcut("Ctrl+S"),
        MenuItem::new("undo", "Undo").disabled("Nothing to undo"),
        MenuItem::separator(),
        MenuItem::new("grid", "Grid").checked(true),
        MenuItem::new("recent", "Recent").submenu([MenuItem::new("a", "A"), more]),
    ]);
    let scene = button("Scene").id("scene");
    let scene = scene.children(open.then(|| menu.build()));
    let padding = EdgeInsets::all(20.0);
    column()
        .padding(padding)
        .children([scene, button("other").id("other")])
}

fn keys(keys: &[UiKey]) -> UiInput {
    UiInput {
        keyboard: keys.iter().copied().map(key).collect(),
        ..Default::default()
    }
}

/// A HUD whose menu opened with the keyboard.
fn opened() -> Hud {
    let mut hud = hud();
    hud.frame(&root(false), focus("scene"));
    hud.frame(&root(true), UiInput::default());
    hud
}

/// The frame in which `pressed` acts, and the one after it without input, in which a
/// submenu takes focus.
fn press(hud: &mut Hud, pressed: UiKey) -> UiFrame {
    let frame = hud.frame(&root(true), keys(&[pressed]));
    hud.frame(&root(true), UiInput::default());
    frame
}

fn focus_after(hud: &mut Hud, pressed: UiKey) -> String {
    press(hud, pressed);
    let frame = hud.frame(&root(true), UiInput::default());
    focused(&frame).unwrap_or_default().to_owned()
}

/// The pointer at the middle of the element `id` for `delta_time`.
fn over(frame: &UiFrame, id: &str, delta_time: f32) -> UiInput {
    UiInput {
        pointer_position: Some(rect(frame, id).center()),
        delta_time,
        ..Default::default()
    }
}

fn rest(hud: &mut Hud, id: &str) -> UiFrame {
    let frame = hud.frame(&root(true), UiInput::default());
    let input = over(&frame, id, 0.0);
    hud.frame(&root(true), input);
    let input = over(&frame, id, 0.3);
    hud.frame(&root(true), input.clone());
    hud.frame(&root(true), input)
}

fn shows(frame: &UiFrame, id: &str) -> bool {
    frame.layout.find(&id.into()).is_some()
}

fn click(hud: &mut Hud, id: &str) -> UiFrame {
    let frame = hud.frame(&root(true), UiInput::default());
    let middle = rect(&frame, id).center();
    hud.click(&root(true), middle.x, middle.y)
}

#[test]
fn a_menu_shows_its_items_with_their_marks_and_shortcuts() {
    let frame = hud().frame(&root(true), UiInput::default());
    let (scene, menu) = (rect(&frame, "scene"), rect(&frame, "menu"));
    assert_eq!((menu.min.x, menu.min.y), (scene.min.x, scene.max.y + 4.0));
    let items = ["save", "undo", "grid", "recent"].map(|id| rect(&frame, id));
    assert!(items.iter().all(|item| item.width() == items[0].width()));
    assert!(items.windows(2).all(|pair| pair[1].min.y >= pair[0].max.y));
    // The separator has its space between the second and the third.
    assert!((items[2].min.y - items[1].max.y - 9.0).abs() < 0.01);

    // The labels start in one line, also where nothing is checked.
    let labels = ["Save", "Undo", "Grid", "Recent"].map(|text| painted_text(&frame, text));
    assert!(labels
        .iter()
        .all(|it| it.position.x == labels[0].position.x));
    let shortcut = painted_text(&frame, "Ctrl+S");
    assert_eq!(shortcut.anchor, Anchor::CenterRight);
    assert!(shortcut.color.a < labels[0].color.a);
    let marks = |command: &&PaintCommand| matches!(command, PaintCommand::FillTriangleMesh { .. });
    assert_eq!(frame.paint_commands.iter().filter(marks).count(), 1);
    assert!(!shows(&frame, "a"));
}

#[test]
fn the_arrows_move_through_the_items_and_wrap_around() {
    let mut hud = opened();
    let first = hud.frame(&root(true), UiInput::default());
    assert_eq!(focused(&first), Some("save"));
    assert!(first.captured_keyboard);
    // The disabled item and the separator are left out.
    let moves = [
        (UiKey::ArrowDown, "grid"),
        (UiKey::ArrowDown, "recent"),
        (UiKey::ArrowDown, "save"),
        (UiKey::ArrowUp, "recent"),
        (UiKey::ArrowLeft, "recent"),
        (UiKey::ArrowUp, "grid"),
        (UiKey::ArrowRight, "grid"),
    ];
    for (pressed, item) in moves {
        assert_eq!(focus_after(&mut hud, pressed), item, "{pressed:?}");
    }
}

#[test]
fn enter_picks_an_item_and_asks_to_close_the_menu() {
    let mut hud = opened();
    let picked = hud.frame(&root(true), keys(&[UiKey::ArrowDown, UiKey::Enter]));
    assert!(picked.clicked("grid") && picked.close_requested("menu"));
    let closed = hud.frame(&root(false), UiInput::default());
    assert_eq!(focused(&closed), Some("scene"));
    assert!(!closed.captured_keyboard);
}

#[test]
fn right_and_enter_open_a_submenu_and_left_and_escape_close_it() {
    for (open, close) in [
        (UiKey::ArrowRight, UiKey::ArrowLeft),
        (UiKey::Enter, UiKey::Escape),
    ] {
        let mut hud = opened();
        press(&mut hud, UiKey::ArrowUp);
        // It shows in the frame of the key.
        let opening = hud.frame(&root(true), keys(&[open]));
        assert!(shows(&opening, "a") && !opening.close_requested("menu"));
        assert_eq!(
            focused(&hud.frame(&root(true), UiInput::default())),
            Some("a")
        );
        assert_eq!(focus_after(&mut hud, UiKey::ArrowDown), "more");
        assert_eq!(focus_after(&mut hud, open), "b");

        for (item, gone) in [("more", "b"), ("recent", "a")] {
            let closing = press(&mut hud, close);
            assert!(!closing.close_requested("menu"));
            let frame = hud.frame(&root(true), UiInput::default());
            assert_eq!(focused(&frame), Some(item));
            assert!(!shows(&frame, gone));
        }
    }
    let mut hud = opened();
    assert!(press(&mut hud, UiKey::Escape).close_requested("menu"));
}

#[test]
fn keys_right_after_a_submenu_opened_are_its_own() {
    let mut hud = opened();
    press(&mut hud, UiKey::ArrowUp);
    hud.frame(&root(true), keys(&[UiKey::ArrowRight]));
    let frame = hud.frame(&root(true), keys(&[UiKey::ArrowDown]));
    assert_eq!(focused(&frame), Some("more"));
}

#[test]
fn a_pick_in_a_submenu_asks_to_close_the_whole_menu() {
    let mut hud = opened();
    press(&mut hud, UiKey::ArrowUp);
    press(&mut hud, UiKey::ArrowRight);
    let picked = hud.frame(&root(true), keys(&[UiKey::Enter]));
    assert!(picked.clicked("a") && picked.close_requested("menu"));
    // Open again, it starts without the submenu.
    hud.frame(&root(false), UiInput::default());
    assert!(!shows(&hud.frame(&root(true), UiInput::default()), "a"));
}

#[test]
fn the_pointer_opens_and_changes_submenus_once_it_rests() {
    let mut hud = hud();
    let first = hud.frame(&root(true), UiInput::default());
    hud.frame(&root(true), over(&first, "recent", 0.0));
    let soon = hud.frame(&root(true), over(&first, "recent", 0.1));
    assert!(!shows(&soon, "a"));
    let open = rest(&mut hud, "recent");
    assert!(shows(&open, "a"));
    // Its item stays marked while the pointer is in the submenu.
    let marked = style(&open, "recent").background;
    let deeper = rest(&mut hud, "more");
    assert!(shows(&deeper, "b"));
    assert_eq!(style(&deeper, "recent").background, marked);

    // On its way over another item it closes nothing.
    hud.frame(&root(true), over(&first, "grid", 0.0));
    let passing = hud.frame(&root(true), over(&first, "grid", 0.1));
    assert!(shows(&passing, "a"));
    let back = rest(&mut hud, "recent");
    assert!(shows(&back, "a") && !shows(&back, "b"));
    assert!(!shows(&rest(&mut hud, "grid"), "a"));
}

#[test]
fn a_submenu_lies_beside_its_item_with_the_first_items_level() {
    let mut hud = hud();
    let open = rest(&mut hud, "recent");
    let (item, menu) = (rect(&open, "recent"), rect(&open, "recent-submenu"));
    assert_eq!(menu.min.x, item.max.x + 4.0);
    assert_eq!(rect(&open, "a").min.y, item.min.y);
}

#[test]
fn clicks_pick_items_in_every_open_menu() {
    let mut hud = hud();
    let opening = click(&mut hud, "recent");
    assert!(shows(&opening, "a") && !opening.close_requested("menu"));
    let picked = click(&mut hud, "a");
    assert!(picked.clicked("a") && picked.close_requested("menu"));
    // The menu under the submenu takes the pointer too.
    let picked = click(&mut hud, "save");
    assert!(picked.clicked("save") && picked.close_requested("menu"));
}

#[test]
fn a_press_outside_closes_the_menu_with_all_its_submenus() {
    let mut hud = hud();
    rest(&mut hud, "recent");
    assert!(shows(&rest(&mut hud, "more"), "b"));
    let pressed = hud.point(&root(true), 550.0, 390.0, true);
    assert!(pressed.close_requested("menu"));
    let closed = hud.frame(&root(false), UiInput::default());
    assert!(!shows(&closed, "a") && closed.dialog.is_none());
}

#[test]
fn a_press_outside_a_menu_leaves_the_popover_it_opened_from() {
    let root = |menu: bool| {
        let popover = Popover::new("popover").build().child(root(menu));
        column().child(button("open").id("open").child(popover))
    };
    let mut hud = hud();
    hud.frame(&root(false), UiInput::default());
    hud.frame(&root(true), UiInput::default());
    let pressed = hud.point(&root(true), 550.0, 390.0, true);
    assert!(pressed.close_requested("menu") && !pressed.close_requested("popover"));
}

#[test]
fn the_reason_of_a_disabled_item_lies_beside_the_menu_where_there_is_room() {
    for right in [false, true] {
        let build = || {
            let anchor = if right {
                Anchor::TopRight
            } else {
                Anchor::TopLeft
            };
            let menu = root(true).anchor(anchor);
            stack()
                .width(UiLength::Fill)
                .height(UiLength::Fill)
                .child(menu)
        };
        let mut hud = hud();
        let first = hud.frame(&build(), UiInput::default());
        hud.frame(&build(), over(&first, "undo", 0.0));
        let frame = hud.frame(&build(), over(&first, "undo", 0.5));
        let (menu, item) = (rect(&frame, "menu"), frame.layout.find(&"undo".into()));
        let item = item.unwrap();
        let tip = item.tooltip.as_ref().unwrap().rect;
        if right {
            assert!(tip.max.x <= menu.min.x, "{tip:?} {menu:?}");
        } else {
            assert!(tip.min.x >= menu.max.x, "{tip:?} {menu:?}");
        }
        assert!((tip.center().y - item.rect.center().y).abs() < 0.01);
    }
}

#[test]
fn a_disabled_item_cannot_be_picked_and_says_why() {
    let mut hud = hud();
    let clicked = click(&mut hud, "undo");
    assert!(!clicked.clicked("undo") && !clicked.close_requested("menu"));
    let says = |frame: &UiFrame| {
        let is_it = |it: &PaintCommand| matches!(it, PaintCommand::Text(text) if text.text == "Nothing to undo");
        frame.paint_commands.iter().any(is_it)
    };
    assert!(!says(&clicked));
    assert!(says(&rest(&mut hud, "undo")));
}

#[test]
fn the_arrows_go_on_from_the_item_under_the_pointer() {
    let mut hud = hud();
    let hovered = rest(&mut hud, "grid");
    assert!(hovered.hovered("grid") && !hovered.response("grid").focus_visible);
    let pointer = over(&hovered, "grid", 0.3);
    let down = UiInput {
        keyboard: vec![key(UiKey::ArrowDown)],
        ..pointer.clone()
    };
    let moved = hud.frame(&root(true), down);
    assert_eq!(focused(&moved), Some("recent"));
    // The pointer does not mark a second item until it moves again.
    let still = hud.frame(&root(true), pointer);
    assert_eq!(focused(&still), Some("recent"));
    assert!(!still.hovered("grid"));
    let resting = Theme::default().list_row.resting.background;
    assert_eq!(style(&still, "grid").background, resting);
    assert!(rest(&mut hud, "save").hovered("save"));

    // Enter picks the item that only the pointer marks.
    let mut hud = self::hud();
    let hovered = rest(&mut hud, "grid");
    let enter = |pointer: UiInput| UiInput {
        keyboard: vec![key(UiKey::Enter)],
        ..pointer
    };
    let picked = hud.frame(&root(true), enter(over(&hovered, "grid", 0.0)));
    assert!(picked.clicked("grid"));
}

#[test]
fn enter_picks_nothing_once_the_pointer_left_the_item() {
    for pressed in [UiKey::Enter, UiKey::Space] {
        // Onto a disabled item, and out of the menu.
        let undo = rect(&hud().frame(&root(true), UiInput::default()), "undo").center();
        for to in [undo, UiPoint::new(590.0, 390.0)] {
            let mut hud = hud();
            assert!(rest(&mut hud, "save").hovered("save"));
            let left = UiInput {
                pointer_position: Some(to),
                keyboard: vec![key(pressed)],
                ..Default::default()
            };
            let frame = hud.frame(&root(true), left);
            assert!(!frame.clicked("save") && !frame.close_requested("menu"));
        }
    }
}

#[test]
fn the_item_under_the_pointer_is_marked_when_it_closes_a_submenu() {
    let mut hud = opened();
    press(&mut hud, UiKey::ArrowUp);
    press(&mut hud, UiKey::ArrowRight);
    let closed = rest(&mut hud, "save");
    assert!(!shows(&closed, "a") && closed.hovered("save"));
    assert_eq!(focused(&closed), Some("save"));
    let enter = UiInput {
        keyboard: vec![key(UiKey::Enter)],
        ..over(&closed, "save", 0.0)
    };
    assert!(hud.frame(&root(true), enter).clicked("save"));
}

#[test]
fn a_submenu_gives_focus_back_to_its_own_item() {
    let item =
        |id: &str, inside: &str| MenuItem::new(id, id).submenu([MenuItem::new(inside, inside)]);
    let menu = Menu::new("menu").items([item("one", "in one"), item("two", "in two")]);
    let root = column().child(button("Scene").id("scene").child(menu.build()));
    let mut hud = hud();
    let mut frame = hud.frame(&root, UiInput::default());
    for id in ["one", "two"] {
        for delta_time in [0.0, 0.3, 0.0] {
            frame = hud.frame(&root, over(&frame, id, delta_time));
        }
    }
    assert!(shows(&frame, "in two") && !shows(&frame, "in one"));
    let resting = over(&frame, "two", 0.0);
    let left = UiInput {
        keyboard: vec![key(UiKey::ArrowLeft)],
        ..resting.clone()
    };
    hud.frame(&root, left);
    let closed = hud.frame(&root, resting);
    assert!(!shows(&closed, "in two"));
    assert_eq!(focused(&closed), Some("two"));
}

#[test]
fn keys_close_a_submenu_under_a_resting_pointer() {
    for pressed in [UiKey::Escape, UiKey::ArrowLeft] {
        let mut hud = hud();
        let open = rest(&mut hud, "recent");
        assert!(shows(&open, "a"));
        let resting = over(&open, "recent", 0.3);
        let close = UiInput {
            keyboard: vec![key(pressed)],
            ..resting.clone()
        };
        hud.frame(&root(true), close.clone());
        for _ in 0..3 {
            let frame = hud.frame(&root(true), resting.clone());
            assert!(!shows(&frame, "a"), "{pressed:?}");
            assert_eq!(focused(&frame), Some("recent"));
            assert!(frame.response("recent").focus_visible);
        }
        if pressed == UiKey::Escape {
            assert!(hud.frame(&root(true), close).close_requested("menu"));
        }
        // It opens again once the pointer moved and rests there.
        let mut moved = over(&open, "recent", 0.0);
        moved.pointer_position.as_mut().unwrap().x += 1.0;
        assert!(!shows(&hud.frame(&root(true), moved.clone()), "a"));
        moved.delta_time = 0.3;
        hud.frame(&root(true), moved.clone());
        assert!(shows(&hud.frame(&root(true), moved), "a"));
    }
}

#[test]
fn a_gamepad_works_through_a_menu_and_its_submenus() {
    let mut hud = opened();
    let mut pad = GamepadFrame::default();
    let mut press = |button: GamepadButton| {
        let mut held = GamepadState::default();
        held.set_button(button, true);
        // The frame of the press, and the one after it.
        [held, GamepadState::default()].map(|state| {
            pad.advance(state);
            let input = UiInput {
                gamepad: pad,
                ..Default::default()
            };
            hud.frame(&root(true), input)
        })
    };
    press(GamepadButton::DPadUp);
    let [_, open] = press(GamepadButton::DPadRight);
    assert_eq!(focused(&open), Some("a"));
    let [closing, back] = press(GamepadButton::East);
    assert_eq!(focused(&back), Some("recent"));
    assert!(!closing.close_requested("menu"));
    let [_, open] = press(GamepadButton::South);
    assert_eq!(focused(&open), Some("a"));
    let [picked, _] = press(GamepadButton::South);
    assert!(picked.clicked("a") && picked.close_requested("menu"));
    press(GamepadButton::DPadLeft);
    let [closing, _] = press(GamepadButton::East);
    assert!(closing.close_requested("menu"));
}

#[test]
fn a_menu_longer_than_the_view_scrolls_to_the_focused_item() {
    let items = (0..40).map(|index| MenuItem::new(format!("item-{index}"), "Item"));
    let long = column()
        .child(sized_box())
        .child(Menu::new("menu").items(items).build());
    let mut hud = hud();
    hud.frame(&long, UiInput::default());
    let last = hud.frame(&long, keys(&[UiKey::ArrowUp]));
    assert_eq!(focused(&last), Some("item-39"));
    let menu = rect(&last, "menu");
    assert_eq!((menu.min.y, menu.max.y), (4.0, 396.0));
    let last = hud.frame(&long, UiInput::default());
    assert!(rect(&last, "item-39").max.y <= menu.max.y);
}

/// A row with the menu of a right click at `at`.
fn row_with_menu(at: Option<UiPoint>) -> Element {
    let row = |id: &str| {
        text(id)
            .id(id)
            .width(UiLength::Px(300.0))
            .height(UiLength::Px(30.0))
    };
    let menu = at.map(|at| {
        let items = [MenuItem::new("delete", "Delete")];
        Menu::new("row-menu").items(items).at(at).build()
    });
    column().children([row("one").children(menu), row("two")])
}

fn right(x: f32, y: f32, secondary_down: bool) -> UiInput {
    UiInput {
        pointer_position: Some(UiPoint::new(x, y)),
        secondary_down,
        ..Default::default()
    }
}

#[test]
fn a_right_click_opens_a_menu_where_it_landed() {
    let mut hud = hud();
    hud.frame(&row_with_menu(None), right(120.0, 10.0, true));
    let clicked = hud.frame(&row_with_menu(None), right(120.0, 10.0, false));
    let at = clicked.right_clicked("one");
    assert_eq!(at, Some(UiPoint::new(120.0, 10.0)));
    let open = hud.frame(&row_with_menu(at), UiInput::default());
    assert_eq!(rect(&open, "row-menu").min, UiPoint::new(120.0, 14.0));
}

#[test]
fn a_right_click_elsewhere_closes_a_menu_and_counts_there() {
    let mut hud = hud();
    let open = row_with_menu(Some(UiPoint::new(120.0, 100.0)));
    let closed = row_with_menu(None);
    hud.frame(&open, UiInput::default());
    let pressed = hud.frame(&open, right(50.0, 45.0, true));
    assert!(pressed.close_requested("row-menu"));
    hud.frame(&closed, right(50.0, 45.0, true));
    let released = hud.frame(&closed, right(50.0, 45.0, false));
    assert!(released.right_clicked("two").is_some());
}

#[test]
fn a_quick_right_click_elsewhere_counts_there_too() {
    let mut hud = hud();
    let open = row_with_menu(Some(UiPoint::new(120.0, 100.0)));
    let closed = row_with_menu(None);
    hud.frame(&open, UiInput::default());
    let pressed = hud.frame(&open, right(50.0, 45.0, true));
    assert!(pressed.close_requested("row-menu"));
    // The button is up again in the frame in which the menu is gone.
    let up = right(50.0, 45.0, false);
    let first = hud.frame(&closed, up.clone());
    let second = hud.frame(&closed, up.clone());
    let clicks = [&first, &second].map(|frame| frame.right_clicked("two").is_some());
    assert_eq!(clicks, [false, true]);
    assert!(hud.frame(&closed, up).right_clicked("two").is_none());
}

#[test]
fn a_right_click_beside_a_menu_that_stays_open_is_over_with_its_release() {
    let mut hud = hud();
    let open = row_with_menu(Some(UiPoint::new(120.0, 100.0)));
    let closed = row_with_menu(None);
    hud.frame(&open, UiInput::default());
    hud.frame(&open, right(50.0, 45.0, true));
    hud.frame(&open, right(50.0, 45.0, false));
    for _ in 0..2 {
        let frame = hud.frame(&closed, right(50.0, 45.0, false));
        assert!(frame.right_clicked("two").is_none());
    }
}
