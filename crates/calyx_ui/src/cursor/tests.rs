use crate::tests::hud::Hud;
use crate::*;

fn hud() -> Hud {
    Hud::new(Theme::default(), UiSize::new(400.0, 300.0))
}

fn sized(element: Element) -> Element {
    element
        .width(UiLength::Px(100.0))
        .height(UiLength::Px(40.0))
}

/// The cursor while the pointer is at `x`, `y` over `root`.
fn cursor_at(root: &Element, x: f32, y: f32) -> Option<UiCursor> {
    hud().point(root, x, y, false).cursor
}

/// The cursor over the middle of `element`.
fn cursor_over(element: Element) -> Option<UiCursor> {
    cursor_at(&column().child(sized(element)), 50.0, 20.0)
}

/// Every widget that has a cursor without the game setting one.
fn widgets() -> Vec<(Element, UiCursor)> {
    let tabs = tab_controls(&Theme::default(), "tab", [("tab", "Tab")]);
    let tab = tabs.children.into_iter().next().unwrap();
    vec![
        (button("Play").id("button"), UiCursor::Hand),
        (icon_button("icon").id("icon"), UiCursor::Hand),
        (
            labeled_icon_button("icon", "Save").id("save"),
            UiCursor::Hand,
        ),
        (tab, UiCursor::Hand),
        (checkbox("On", true).id("checkbox"), UiCursor::Hand),
        (radio_button("Low", false).id("radio"), UiCursor::Hand),
        (ListRow::new(text("Row")).build().id("row"), UiCursor::Hand),
        (
            Slider::new("slider", 0.5, 0.0..=1.0).build(),
            UiCursor::Hand,
        ),
        (TextField::new("field", "").build(), UiCursor::Text),
    ]
}

#[test]
fn clickable_widgets_show_a_hand_and_text_fields_a_text_cursor() {
    for (widget, cursor) in widgets() {
        let id = widget.id.clone();
        assert_eq!(cursor_over(widget), Some(cursor), "{id:?}");
    }
}

#[test]
fn a_disabled_widget_shows_no_cursor_of_its_own() {
    for (widget, _) in widgets() {
        let id = widget.id.clone();
        assert_eq!(cursor_over(widget.disabled(true)), None, "{id:?}");
    }
}

#[test]
fn the_game_overrides_the_cursor_of_every_widget() {
    for disabled in [false, true] {
        for (widget, _) in widgets() {
            let id = widget.id.clone();
            let widget = widget.cursor(UiCursor::NotAllowed).disabled(disabled);
            assert_eq!(cursor_over(widget), Some(UiCursor::NotAllowed), "{id:?}");
        }
    }
}

#[test]
fn elements_that_take_no_clicks_set_no_cursor() {
    assert_eq!(cursor_over(button("No id")), None);
    assert_eq!(cursor_over(panel().id("panel")), None);
    let label = button("Label").id("label");
    assert_eq!(cursor_over(label.pointer_events(PointerEvents::None)), None);
    // Beside every element.
    let root = column().child(sized(button("Play").id("play")));
    assert_eq!(cursor_at(&root, 300.0, 200.0), None);
    let mut hud = hud();
    hud.point(&root, 50.0, 20.0, false);
    assert_eq!(hud.frame(&root, UiInput::default()).cursor, None);
}

#[test]
fn the_innermost_element_with_a_cursor_decides() {
    // From left to right: a plain element, a field, a button that is off, and
    // the row itself.
    let row = |cursor: Option<UiCursor>| {
        let mut row = row().id("row").width(UiLength::Px(400.0)).children([
            sized(container()).id("plain"),
            sized(TextField::new("field", "").build()),
            sized(button("Off")).id("off").disabled(true),
        ]);
        if let Some(cursor) = cursor {
            row = row.cursor(cursor);
        }
        row
    };
    let grab = Some(UiCursor::Grab);
    assert_eq!(cursor_at(&row(grab), 50.0, 20.0), grab);
    assert_eq!(cursor_at(&row(grab), 150.0, 20.0), Some(UiCursor::Text));
    assert_eq!(cursor_at(&row(grab), 250.0, 20.0), None);
    assert_eq!(cursor_at(&row(grab), 350.0, 20.0), grab);
    assert_eq!(cursor_at(&row(None), 50.0, 20.0), None);
}

#[test]
fn what_lies_over_an_element_blocks_its_cursor() {
    let under = || sized(button("Under").id("under"));
    let covered = stack().children([under(), sized(container()).id("cover")]);
    assert_eq!(cursor_at(&covered, 50.0, 20.0), None);
    let seen_through = sized(container())
        .id("cover")
        .pointer_events(PointerEvents::None);
    let seen_through = stack().children([under(), seen_through]);
    assert_eq!(cursor_at(&seen_through, 50.0, 20.0), Some(UiCursor::Hand));

    // The dialog is in the middle of the view.
    let ok = sized(button("OK").id("ok"));
    let dialog = Dialog::new("dialog").build().child(ok);
    let root = column().children([under(), dialog]);
    assert_eq!(cursor_at(&root, 50.0, 20.0), None);
    assert_eq!(cursor_at(&root, 200.0, 150.0), Some(UiCursor::Hand));
}

#[test]
fn an_element_that_holds_the_pointer_keeps_its_cursor() {
    let handle = |cursor| sized(container()).id("handle").cursor(cursor);
    let root =
        |cursor| column().children([handle(cursor), sized(TextField::new("field", "").build())]);
    let grab = root(UiCursor::Grab);
    let mut hud = hud();
    let at = |y, pointer_down| UiInput {
        pointer_position: Some(UiPoint::new(50.0, y)),
        pointer_down,
        ..Default::default()
    };
    hud.point(&grab, 50.0, 20.0, true);
    // Over the field, then beside everything.
    assert_eq!(
        hud.frame(&grab, at(60.0, true)).cursor,
        Some(UiCursor::Grab)
    );
    assert_eq!(
        hud.frame(&grab, at(250.0, true)).cursor,
        Some(UiCursor::Grab)
    );
    // The game can change it on the way.
    let grabbing = root(UiCursor::Grabbing);
    let dragged = hud.frame(&grabbing, at(250.0, true));
    assert_eq!(dragged.cursor, Some(UiCursor::Grabbing));
    // Once let go, what is under the pointer decides again.
    let released = hud.frame(&grab, at(60.0, false));
    assert_eq!(released.cursor, Some(UiCursor::Text));
}

#[test]
fn a_dragged_slider_keeps_its_hand_off_the_track() {
    let root = column().child(Slider::new("slider", 0.5, 0.0..=1.0).build());
    let mut hud = hud();
    hud.point(&root, 50.0, 10.0, true);
    let below = UiInput {
        pointer_position: Some(UiPoint::new(300.0, 250.0)),
        pointer_down: true,
        ..Default::default()
    };
    assert_eq!(hud.frame(&root, below).cursor, Some(UiCursor::Hand));
}

#[test]
fn a_menu_item_shows_a_hand_and_its_menu_hides_the_cursor_of_the_button() {
    let items = [MenuItem::new("save", "Save"), MenuItem::separator()];
    let menu = Menu::new("menu").items(items).build();
    let root = column().child(sized(button("File").id("file")).child(menu));
    let mut hud = hud();
    let frame = hud.point(&root, 0.0, 200.0, false);
    let item = crate::tests::hud::rect(&frame, "save").center();
    assert_eq!(
        hud.point(&root, item.x, item.y, false).cursor,
        Some(UiCursor::Hand)
    );
    let menu = crate::tests::hud::rect(&frame, "menu");
    let edge = hud.point(&root, menu.min.x + 1.0, menu.max.y - 1.0, false);
    assert_eq!(edge.cursor, None);
}

#[test]
fn a_text_field_shows_the_text_cursor_over_its_padding_too() {
    let field = TextField::new("field", "").build();
    let root = column().child(sized(field.padding(EdgeInsets::all(12.0))));
    for (x, y) in [(50.0, 20.0), (3.0, 3.0), (97.0, 37.0)] {
        assert_eq!(cursor_at(&root, x, y), Some(UiCursor::Text), "{x}, {y}");
    }
}
