use crate::ui::tests::hud::{focus, painted_text, rect, style, Hud};
use crate::ui::*;

const VIEW: UiSize = UiSize::new(800.0, 400.0);
/// The side of an icon at the default font size of a button.
const SIDE: f32 = 16.0 * 1.2;

fn hud() -> Hud {
    Hud::new(Theme::default(), VIEW)
}

/// The rectangle and tint of the icon the frame paints.
fn painted_icon(frame: &UiFrame) -> (UiRect, UiColor) {
    let icon = frame
        .paint_commands
        .iter()
        .find_map(|command| match command {
            PaintCommand::Image { rect, tint, .. } => Some((*rect, *tint)),
            _ => None,
        });
    icon.unwrap()
}

#[test]
fn an_icon_button_is_a_square_around_its_icon() {
    let close = icon_button("icons/close").id("close");
    let frame = hud().frame(&close, UiInput::default());
    let padding = Theme::default().spacing.md;
    let side = SIDE + 2.0 * padding;
    assert_eq!(
        rect(&frame, "close"),
        UiRect::from_min_size(UiPoint::ZERO, UiSize::new(side, side))
    );
    let icon = UiRect::from_min_size(UiPoint::new(padding, padding), UiSize::new(SIDE, SIDE));
    assert_eq!(painted_icon(&frame).0, icon);
}

#[test]
fn a_labeled_icon_button_fits_the_icon_the_gap_and_the_label() {
    let theme = Theme::default();
    let label = UiContext::default().measure_text(theme.text.label.font, 16.0, "Save");
    let save = labeled_icon_button("icons/save", "Save").id("save");
    let frame = hud().frame(&save, UiInput::default());
    let Spacing { md, lg, .. } = theme.spacing;
    let width = 2.0 * lg + SIDE + md + label.width;
    assert!((rect(&frame, "save").width() - width).abs() < 0.01);
    assert_eq!(painted_icon(&frame).0.min.x, lg);
    let text = painted_text(&frame, "Save");
    // The label sits in the middle of what the icon leaves, which is its width.
    let middle = lg + SIDE + md + label.width / 2.0;
    assert!((text.position.x - middle).abs() < 0.01);
    assert!((text.max_width.unwrap() - label.width).abs() < 0.01);
}

#[test]
fn the_icon_of_a_wide_button_stays_at_its_left() {
    let save = labeled_icon_button("icons/save", "Save").width(UiLength::Px(400.0));
    let frame = hud().frame(&save, UiInput::default());
    let Spacing { md, lg, .. } = Theme::default().spacing;
    assert_eq!(painted_icon(&frame).0.min.x, lg);
    let middle = (lg + SIDE + md + 400.0 - lg) / 2.0;
    assert!((painted_text(&frame, "Save").position.x - middle).abs() < 0.01);
}

#[test]
fn a_button_smaller_than_its_icon_shrinks_it() {
    let size = UiLength::Px(26.0);
    let close = icon_button("icons/close").width(size).height(size);
    let (icon, _) = painted_icon(&hud().frame(&close, UiInput::default()));
    assert_eq!(icon.size(), UiSize::new(10.0, 10.0));
}

#[test]
fn an_icon_has_the_text_color_of_every_role_and_state() {
    let looks = Theme::default().buttons;
    for look in [
        looks.primary,
        looks.secondary,
        looks.destructive,
        looks.choice,
    ] {
        let save = || {
            labeled_icon_button("icons/save", "Save")
                .id("save")
                .look(look)
        };
        let check = |frame: UiFrame, state: StateLook| {
            assert_eq!(painted_icon(&frame).1, state.text);
            assert_eq!(painted_text(&frame, "Save").color, state.text);
            assert_eq!(style(&frame, "save").background, state.background);
        };
        check(hud().frame(&save(), UiInput::default()), look.resting);
        check(hud().point(&save(), 20.0, 10.0, false), look.hovered);
        check(hud().point(&save(), 20.0, 10.0, true), look.pressed);
        check(hud().frame(&save(), focus("save")), look.focused);
        let selected = save().selected(true);
        check(hud().frame(&selected, UiInput::default()), look.selected);
        let disabled = save().disabled(true);
        check(hud().point(&disabled, 20.0, 10.0, true), look.disabled);
    }
}

#[test]
fn a_disabled_button_takes_no_clicks_or_focus() {
    let buttons = [
        button("Save"),
        icon_button("icons/save"),
        labeled_icon_button("icons/save", "Save"),
    ];
    for button in buttons {
        let button = button.id("save");
        assert!(hud().click(&button, 10.0, 10.0).clicked("save"));
        assert!(hud().frame(&button, focus("save")).focused().is_some());

        let button = button.disabled(true);
        let clicked = hud().click(&button, 10.0, 10.0);
        assert!(!clicked.clicked("save") && clicked.focused().is_none());
        assert!(hud().frame(&button, focus("save")).focused().is_none());
        let tab = UiInput {
            keyboard: vec![UiKeyboardEvent::Key(UiKey::Tab)],
            ..Default::default()
        };
        assert!(hud().frame(&button, tab).focused().is_none());
    }
}
