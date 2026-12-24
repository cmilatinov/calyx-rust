use crate::ui::tests::hud::{rect, style, Hud};
use crate::ui::*;

const VIEW: UiSize = UiSize::new(400.0, 300.0);
const TABS: [(&str, &str); 3] = [
    ("tab-video", "Video"),
    ("tab-audio", "Audio"),
    ("tab-keys", "Controls"),
];

fn hud() -> Hud {
    Hud::new(Theme::default(), VIEW)
}

fn controls(selected: &str) -> Element {
    tab_controls(&Theme::default(), selected, TABS)
}

fn content(selected: &str) -> Element {
    let page = |id: &str| sized_box().id(format!("{id}-page"));
    tab_content(selected, TABS.map(|(id, _)| (id, page(id))))
}

/// The ids of the tab contents in the frame.
fn shown(frame: &UiFrame) -> Vec<&str> {
    let ids = TABS.map(|(id, _)| (id, format!("{id}-page").into()));
    let shown = ids
        .iter()
        .filter(|(_, page)| frame.layout.find(page).is_some());
    shown.map(|(id, _)| *id).collect()
}

#[test]
fn only_the_selected_tab_is_marked() {
    let look = Theme::default().buttons.choice;
    let frame = hud().frame(&controls("tab-audio"), UiInput::default());
    let background = |id| style(&frame, id).background;
    assert_eq!(background("tab-video"), look.resting.background);
    assert_eq!(background("tab-audio"), look.selected.background);
    assert_eq!(background("tab-keys"), look.resting.background);
    assert_eq!(
        style(&frame, "tab-audio").border.color,
        look.selected.border
    );
}

#[test]
fn content_shows_the_tab_the_game_passes_without_any_controls() {
    for (id, _) in TABS {
        let frame = hud().frame(&content(id), UiInput::default());
        assert_eq!(shown(&frame), [id]);
    }
    let frame = hud().frame(&content("tab-none"), UiInput::default());
    assert!(shown(&frame).is_empty());
}

#[test]
fn a_click_on_a_tab_changes_what_shows_only_when_the_game_says_so() {
    let mut hud = hud();
    let mut selected = "tab-video";
    // The controls and the content need not be next to each other.
    let build = |selected| {
        stack()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .children([
                content(selected).anchor(Anchor::TopRight),
                controls(selected).anchor(Anchor::BottomLeft),
            ])
    };
    let root = build(selected);
    let tab = rect(&hud.frame(&root, UiInput::default()), "tab-audio");
    let frame = hud.click(&root, tab.min.x + 5.0, tab.min.y + 5.0);
    assert_eq!(shown(&frame), ["tab-video"]);
    for (id, _) in TABS {
        if frame.clicked(id) {
            selected = id;
        }
    }
    assert_eq!(selected, "tab-audio");
    let frame = hud.frame(&build(selected), UiInput::default());
    assert_eq!(shown(&frame), ["tab-audio"]);
}
