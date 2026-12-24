//! Tab controls and tab content. They are separate elements, which can be
//! anywhere in a HUD. The game keeps the id of the selected tab and passes it
//! to both.

use super::element::{container, row, Element};
use super::theme::Theme;

/// The buttons that choose a tab, side by side. Each tab is an id and a label,
/// and the one whose id is `selected` is marked. Clicking a tab only reports
/// the click on its id, and the game then changes what it passes.
///
/// ```ignore
/// const TABS: [(&str, &str); 2] = [("tab-video", "Video"), ("tab-audio", "Audio")];
///
/// // build_hud
/// tab_controls(ui.theme(), self.tab, TABS)
///
/// // update
/// for (id, _) in TABS {
///     if input.hud_clicked(id) {
///         self.tab = id;
///     }
/// }
/// ```
pub fn tab_controls<'a>(
    theme: &Theme,
    selected: &str,
    tabs: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Element {
    let controls = tabs.into_iter().map(|(id, label)| {
        super::button(label)
            .id(id)
            .look(theme.buttons.choice)
            .selected(id == selected)
    });
    row().gap(theme.spacing.sm).children(controls)
}

/// The content of the tab whose id is `selected`, or nothing when no tab has
/// that id. It fits the content unless it has a size.
///
/// ```ignore
/// tab_content(self.tab, [("tab-video", video), ("tab-audio", audio)])
/// ```
pub fn tab_content<'a>(
    selected: &str,
    tabs: impl IntoIterator<Item = (&'a str, Element)>,
) -> Element {
    let mut tabs = tabs.into_iter();
    let shown = tabs.find(|(id, _)| *id == selected);
    container().children(shown.map(|(_, content)| content))
}

#[cfg(test)]
mod tests;
