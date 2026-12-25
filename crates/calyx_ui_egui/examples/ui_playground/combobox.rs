//! A sample of a combobox for one choice or several: a list that opens below a
//! field, or above it when
//! there is more room, with a search field when it is long. The list is a
//! [`Dialog`], so it lies over the whole page, keeps input to itself, and closes
//! with Escape, B on a gamepad or a click beside it.

use calyx_ui::{
    column, row, text, AlignItems, Anchor, Border, CornerRadius, Dialog, EdgeInsets, Element,
    PointerEventKind, ScrollArea, StylePatch, TextField, Theme, UiColor, UiFont, UiFrame, UiKey,
    UiKeyboardEvent, UiLength, UiPoint, UiRect,
};

use crate::design::{
    caption, floating_edge, hairline, icon, option_look, quiet, swatch, CONTROL_HEIGHT,
    POPUP_MOTION,
};

/// The height of the heading of a group.
const HEAD_HEIGHT: f32 = 27.0;
const SEARCH_HEIGHT: f32 = 36.0;
/// How high the options are at most before they scroll.
const MOST_HEIGHT: f32 = 274.0;
/// Between two options, so that their fills do not touch.
const OPTION_GAP: f32 = 1.0;
/// A list with fewer options has no search field.
const SEARCHABLE_FROM: usize = 6;
/// The least width of a list whose field is narrow.
const LEAST_WIDTH: f32 = 210.0;

/// One of the options of a list.
#[derive(Clone, Copy)]
pub struct Choice {
    pub name: &'static str,
    /// The heading it is listed under, or nothing.
    pub group: &'static str,
    /// What the row says at its end, such as a folder.
    pub hint: &'static str,
    pub color: Option<UiColor>,
}

impl Choice {
    pub const fn new(name: &'static str) -> Self {
        Self::under("", name)
    }

    pub const fn under(group: &'static str, name: &'static str) -> Self {
        Self {
            name,
            group,
            hint: "",
            color: None,
        }
    }
}

/// The list that is open.
struct Open {
    /// The id of the field it belongs to.
    id: String,
    /// Where the field and the view are, in units of the HUD.
    field: UiRect,
    view: UiRect,
    query: String,
    /// The marked option, counted among those that match.
    at: usize,
    /// The option that has focus.
    focused: Option<usize>,
}

/// The comboboxes of a page, of which one can be open.
#[derive(Default)]
pub struct Comboboxes {
    open: Option<Open>,
    /// What gets focus next.
    focus: Option<String>,
}

fn list_id(id: &str) -> String {
    format!("{id}:list")
}

fn search_id(id: &str) -> String {
    format!("{id}:search")
}

fn option_id(id: &str, index: usize) -> String {
    format!("{id}:option:{index}")
}

/// Where `query` is in `name`, whatever the case.
fn matched(name: &str, query: &str) -> Option<usize> {
    name.to_ascii_lowercase()
        .find(&query.trim().to_ascii_lowercase())
}

fn matching<'a>(choices: &'a [Choice], query: &str) -> Vec<&'a Choice> {
    let matches = |choice: &&Choice| matched(choice.name, query).is_some();
    choices.iter().filter(matches).collect()
}

impl Comboboxes {
    /// A field that shows `chosen` and opens `choices`.
    pub fn field(&self, theme: &Theme, id: &str, choices: &[Choice], chosen: &str) -> Element {
        let current = choices.iter().find(|choice| choice.name == chosen);
        let color = current.and_then(|choice| choice.color);
        let field = closed(theme, color, text(chosen), theme.colors.muted.on);
        self.attach(theme, field, id, choices, chosen)
    }

    /// A field for several choices. It names two of them, and counts more.
    pub fn field_of_many(
        &self,
        theme: &Theme,
        id: &str,
        choices: &[Choice],
        chosen: &[&str],
    ) -> Element {
        let name = match chosen {
            [] => quiet(theme, "Nothing chosen"),
            [_] | [_, _] => text(chosen.join(", ")),
            _ => text(format!("{} of {} chosen", chosen.len(), choices.len())),
        };
        let field = closed(theme, None, name, theme.colors.muted.on);
        self.attach_many(theme, field, id, choices, chosen)
    }

    /// A field the player cannot use now.
    pub fn disabled(theme: &Theme, chosen: &str) -> Element {
        let name = text(chosen).text_color(theme.text_field.disabled.text);
        closed(theme, None, name, theme.text_field.disabled.text).disabled(true)
    }

    /// A field that says `name` and opens things to add.
    pub fn add(&self, theme: &Theme, id: &str, choices: &[Choice], name: &str) -> Element {
        let field = field_row(theme).children([
            icon("plus", 14.0, theme.colors.primary.color),
            text(name).width(UiLength::Fill),
            arrow(theme),
        ]);
        self.attach(theme, field, id, choices, "")
    }

    /// Makes `element` open `choices` when it is clicked.
    pub fn attach(
        &self,
        theme: &Theme,
        element: Element,
        id: &str,
        choices: &[Choice],
        chosen: &str,
    ) -> Element {
        self.attach_many(theme, element, id, choices, &[chosen])
    }

    fn attach_many(
        &self,
        theme: &Theme,
        element: Element,
        id: &str,
        choices: &[Choice],
        chosen: &[&str],
    ) -> Element {
        let open = self.open.as_ref().filter(|open| open.id == id);
        let list = open.map(|open| list(theme, open, choices, chosen));
        element.id(id).children(list)
    }

    /// Opens and closes the list of `id`, and returns what the player chose.
    pub fn update(
        &mut self,
        frame: &UiFrame,
        id: &str,
        choices: &[Choice],
        chosen: &str,
    ) -> Option<&'static str> {
        let picked = self.pick(frame, id, choices, chosen)?;
        self.open = None;
        Some(picked)
    }

    /// Opens and closes the list of `id`, which stays open while the player adds
    /// choices to `chosen` and takes them out.
    pub fn update_many(
        &mut self,
        frame: &UiFrame,
        id: &str,
        choices: &[Choice],
        chosen: &mut Vec<&'static str>,
    ) {
        let first = chosen.first().copied().unwrap_or_default();
        let Some(picked) = self.pick(frame, id, choices, first) else {
            return;
        };
        if chosen.contains(&picked) {
            chosen.retain(|name| *name != picked);
        } else {
            chosen.push(picked);
        }
    }

    /// The option the player clicked or sent with Enter in this frame.
    fn pick(
        &mut self,
        frame: &UiFrame,
        id: &str,
        choices: &[Choice],
        chosen: &str,
    ) -> Option<&'static str> {
        let field = frame.layout.find(&id.into()).map(|node| node.rect);
        let is_open = self.open.as_ref().is_some_and(|open| open.id == id);
        let is_searchable = choices.len() >= SEARCHABLE_FROM;
        if !is_open {
            if frame.clicked(id) {
                let place = choices.iter().position(|choice| choice.name == chosen);
                let at = place.filter(|_| !is_searchable).unwrap_or(0);
                self.open = Some(Open {
                    id: id.to_owned(),
                    field: field?,
                    view: frame.layout.rect,
                    query: String::new(),
                    at,
                    focused: None,
                });
                self.focus = Some(if is_searchable {
                    search_id(id)
                } else {
                    option_id(id, at)
                });
            }
            return None;
        }
        let Some(field) = field.filter(|_| !frame.close_requested(list_id(id))) else {
            self.open = None;
            return None;
        };
        let open = self.open.as_mut()?;
        (open.field, open.view) = (field, frame.layout.rect);
        if let Some(query) = frame.text(search_id(id)) {
            if query != open.query {
                (open.query, open.at) = (query.to_owned(), 0);
            }
        }
        let count = matching(choices, &open.query).len();
        let focused = (0..count).find(|&index| frame.response(option_id(id, index)).focused);
        if focused != open.focused {
            open.focused = focused;
            open.at = focused.unwrap_or(open.at);
        }
        for event in &frame.events {
            if event.kind == PointerEventKind::PointerEnter {
                let entered = |&index: &usize| event.element_id.as_str() == option_id(id, index);
                open.at = (0..count).find(entered).unwrap_or(open.at);
            }
        }
        let holder = focused.map_or(search_id(id), |index| option_id(id, index));
        for event in frame.response(holder).keyboard {
            let next = match event {
                UiKeyboardEvent::Key(UiKey::ArrowDown) if open.at + 1 < count => {
                    option_id(id, open.at + 1)
                }
                UiKeyboardEvent::Key(UiKey::ArrowUp) if open.at > 0 => option_id(id, open.at - 1),
                UiKeyboardEvent::Key(UiKey::ArrowUp) if is_searchable => search_id(id),
                _ => continue,
            };
            self.focus = Some(next);
        }
        let clicked = (0..count).find(|&index| frame.clicked(option_id(id, index)));
        let submitted = frame.submitted(search_id(id)).then_some(open.at);
        let index = clicked.or(submitted)?;
        Some(matching(choices, &open.query).get(index)?.name)
    }

    /// Types `query` into the search field of the open list.
    pub fn search(&mut self, query: &str) {
        if let Some(open) = &mut self.open {
            open.query = query.to_owned();
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The element that is to have focus, once.
    pub fn take_focus(&mut self) -> Option<String> {
        self.focus.take()
    }
}

fn closed(theme: &Theme, color: Option<UiColor>, name: Element, arrow: UiColor) -> Element {
    field_row(theme)
        .children(color.map(swatch))
        .children([name.width(UiLength::Fill), icon("down", 12.0, arrow)])
}

fn field_row(theme: &Theme) -> Element {
    row()
        .width(UiLength::Fill)
        .height(UiLength::Px(CONTROL_HEIGHT))
        .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
        .gap(theme.spacing.md)
        .align_items(AlignItems::Center)
        .look(theme.text_field)
        .radius(CornerRadius::all(theme.corners.sm))
}

pub fn arrow(theme: &Theme) -> Element {
    icon("down", 12.0, theme.colors.muted.on).flex_shrink(0.0)
}

fn list(theme: &Theme, open: &Open, choices: &[Choice], chosen: &[&str]) -> Element {
    let spacing = theme.spacing;
    let options = matching(choices, &open.query);
    let is_searchable = choices.len() >= SEARCHABLE_FROM;
    let mut rows = Vec::new();
    let mut height = 2.0 * spacing.xs;
    let mut group = "";
    for (index, choice) in options.iter().enumerate() {
        if choice.group != group {
            group = choice.group;
            height += HEAD_HEIGHT + OPTION_GAP;
            rows.push(
                caption(theme, group)
                    .height(UiLength::Px(HEAD_HEIGHT))
                    .padding(EdgeInsets {
                        left: spacing.md,
                        bottom: 3.0,
                        ..EdgeInsets::ZERO
                    })
                    .text_anchor(Anchor::BottomLeft),
            );
        }
        height += CONTROL_HEIGHT + OPTION_GAP;
        let is_chosen = chosen.contains(&choice.name);
        rows.push(option(theme, open, index, choice, is_chosen));
    }
    if options.is_empty() {
        height += HEAD_HEIGHT + CONTROL_HEIGHT * 0.5;
        let note = format!("Nothing matches \"{}\"", open.query);
        rows.push(quiet(theme, note).padding(EdgeInsets::symmetric(spacing.md, spacing.lg)));
    }

    // It goes to the side of the field with room for it.
    let border = theme.borders.thin;
    let search_height = if is_searchable {
        SEARCH_HEIGHT + border
    } else {
        0.0
    };
    let around = search_height + 2.0 * border;
    let wanted = height.min(MOST_HEIGHT) + around;
    let below = open.view.max.y - open.field.max.y - 2.0 * spacing.xs;
    let above = open.field.min.y - open.view.min.y - 2.0 * spacing.xs;
    let goes_below = wanted <= below || below >= above;
    let shown = wanted.min(if goes_below { below } else { above });
    let top = if goes_below {
        open.field.max.y + spacing.xs
    } else {
        open.field.min.y - spacing.xs - shown
    };
    let width = open.field.width().max(LEAST_WIDTH);
    let left = open.field.min.x.min(open.view.max.x - width - spacing.xs);

    let scrolls = height > shown - around;
    let beside = if scrolls {
        theme.scroll_bar.width + spacing.xs
    } else {
        spacing.xs
    };
    let area = ScrollArea::new(format!("{}:options", open.id))
        .build()
        .width(UiLength::Fill)
        .height(UiLength::Fill)
        .children([column()
            .width(UiLength::Fill)
            .padding(EdgeInsets {
                right: beside,
                ..EdgeInsets::all(spacing.xs)
            })
            .gap(OPTION_GAP)
            .children(rows)]);
    let search = is_searchable.then(|| {
        row()
            .width(UiLength::Fill)
            .height(UiLength::Px(SEARCH_HEIGHT))
            .padding(EdgeInsets::symmetric(spacing.md + 2.0, 0.0))
            .align_items(AlignItems::Center)
            .children([
                icon("search", 14.0, theme.colors.muted.on),
                TextField::new(search_id(&open.id), &open.query)
                    .placeholder("Search")
                    .keep_focus_on_submit()
                    .build()
                    .width(UiLength::Fill)
                    .background(UiColor::TRANSPARENT)
                    .border(Border::none())
                    // The list is marked, not the field in it.
                    .focus_style(StylePatch::default()),
            ])
    });
    let line = is_searchable.then(|| hairline(theme));
    Dialog::new(list_id(&open.id))
        .build()
        .enter(POPUP_MOTION)
        .leave(POPUP_MOTION)
        .anchor(Anchor::TopLeft)
        .margin(EdgeInsets::ZERO)
        .offset(UiPoint::new(left - open.view.min.x, top - open.view.min.y))
        .width(UiLength::Px(width))
        .height(UiLength::Px(shown))
        .padding(EdgeInsets::all(border))
        .gap(0.0)
        .border(floating_edge(theme))
        .children(search)
        .children(line)
        .child(area)
}

fn option(theme: &Theme, open: &Open, index: usize, choice: &Choice, is_chosen: bool) -> Element {
    let accent = theme.colors.primary.color;
    let name = match matched(choice.name, &open.query) {
        Some(start) if !open.query.trim().is_empty() => {
            let (before, rest) = choice.name.split_at(start);
            let (found, after) = rest.split_at(open.query.trim().len());
            row().children([
                text(before),
                text(found).font(UiFont::Bold).text_color(accent),
                text(after),
            ])
        }
        _ => text(choice.name),
    };
    let hint = caption(theme, choice.hint)
        .width(UiLength::Fill)
        .text_anchor(Anchor::CenterRight);
    row()
        .id(option_id(&open.id, index))
        .look(option_look(theme, is_chosen, index == open.at))
        // The marked option is the one with focus.
        .focus_style(StylePatch::default())
        .width(UiLength::Fill)
        .height(UiLength::Px(CONTROL_HEIGHT))
        .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
        .gap(theme.spacing.md)
        .align_items(AlignItems::Center)
        .radius(CornerRadius::all(theme.corners.sm - 1.0))
        .children(choice.color.map(swatch))
        .children([name.flex_shrink(0.0), hint])
        .children(is_chosen.then(|| icon("check", 14.0, accent)))
}
