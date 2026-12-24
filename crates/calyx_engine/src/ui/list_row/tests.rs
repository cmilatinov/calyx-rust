use crate::ui::tests::hud::{focus, rect, style, Hud};
use crate::ui::*;

const VIEW: UiSize = UiSize::new(400.0, 300.0);

fn hud() -> Hud {
    Hud::new(Theme::default(), VIEW)
}

fn square(id: &str, side: f32) -> Element {
    let side = UiLength::Px(side);
    sized_box().id(id).width(side).height(side)
}

/// A row over the whole width with a 20 point icon, a name and a button.
fn server() -> Element {
    ListRow::new(
        text("Harbour")
            .id("name")
            .pointer_events(PointerEvents::None),
    )
    .leading(square("icon", 20.0).pointer_events(PointerEvents::None))
    .trailing(
        button("Join")
            .id("join")
            .stop_going_up(PointerEventKind::Click),
    )
    .build()
    .id("server")
    .width(UiLength::Fill)
}

/// The middle of the element `id`.
fn middle(id: &str) -> (f32, f32) {
    let frame = hud().frame(&server(), UiInput::default());
    let UiRect { min, max } = rect(&frame, id);
    ((min.x + max.x) / 2.0, (min.y + max.y) / 2.0)
}

/// Whether a click on the row or on something in it that lets it through
/// reached the row.
fn reached_row(frame: &UiFrame) -> bool {
    frame.events.iter().any(|event| {
        event.element_id.as_str() == "server"
            && event.kind == PointerEventKind::Click
            && event.phase != EventPhase::Capture
    })
}

#[test]
fn a_row_places_its_content_at_the_start_the_middle_and_the_end() {
    let frame = hud().frame(&server(), UiInput::default());
    let Spacing { md, lg, .. } = Theme::default().spacing;
    let (row, icon) = (rect(&frame, "server"), rect(&frame, "icon"));
    let (name, join) = (rect(&frame, "name"), rect(&frame, "join"));
    assert_eq!(row.width(), VIEW.width);
    assert_eq!(icon.min.x, lg);
    assert_eq!(name.min.x, lg + 20.0 + lg);
    assert_eq!(join.max.x, VIEW.width - lg);
    assert_eq!(row.height(), join.height() + 2.0 * md);
    for part in [icon, name, join] {
        let middle = (part.min.y + part.max.y) / 2.0;
        assert!((middle - row.height() / 2.0).abs() < 0.01);
    }
}

#[test]
fn long_main_content_leaves_the_rest_whole() {
    let row = ListRow::new(text("A very long name ".repeat(20)).id("name"))
        .leading(square("icon", 20.0))
        .trailing(square("ping", 30.0))
        .build()
        .width(UiLength::Fill);
    let frame = hud().frame(&row, UiInput::default());
    let lg = Theme::default().spacing.lg;
    assert_eq!(rect(&frame, "icon").width(), 20.0);
    assert_eq!(rect(&frame, "ping").max.x, VIEW.width - lg);
    assert_eq!(rect(&frame, "name").max.x, VIEW.width - lg - 30.0 - lg);
}

#[test]
fn a_row_needs_only_main_content() {
    let row = ListRow::new(square("main", 20.0)).build().id("row");
    let frame = hud().frame(&row, UiInput::default());
    let lg = Theme::default().spacing.lg;
    assert_eq!(rect(&frame, "row").width(), 20.0 + 2.0 * lg);
}

#[test]
fn a_row_has_the_look_of_the_state_it_is_in() {
    let look = Theme::default().list_row;
    let (x, y) = middle("name");
    let check = |frame: UiFrame, state: StateLook| {
        let style = style(&frame, "server");
        assert_eq!(style.background, state.background);
        assert_eq!(style.border.color, state.border);
    };
    check(hud().frame(&server(), UiInput::default()), look.resting);
    check(hud().point(&server(), x, y, false), look.hovered);
    check(hud().point(&server(), x, y, true), look.pressed);
    check(hud().frame(&server(), focus("server")), look.focused);
    let selected = server().selected(true);
    check(hud().point(&selected, x, y, false), look.selected);
    let disabled = server().disabled(true);
    check(hud().point(&disabled, x, y, true), look.disabled);
}

#[test]
fn a_click_on_the_row_is_the_rows_and_one_on_its_button_is_the_buttons() {
    let (x, y) = middle("name");
    let row = hud().click(&server(), x, y);
    assert!(row.clicked("server") && !row.clicked("join"));
    assert!(reached_row(&row));

    let (x, y) = middle("join");
    let button = hud().click(&server(), x, y);
    assert!(button.clicked("join") && !button.clicked("server"));
    assert!(!reached_row(&button), "the button stops the click");
}

#[test]
fn a_disabled_row_takes_no_clicks() {
    let (x, y) = middle("name");
    let frame = hud().click(&server().disabled(true), x, y);
    assert!(!frame.clicked("server") && !reached_row(&frame));
}
