//! Menus: a popover with items, separators and submenus.

use super::context::UiContext;
use super::element::{text, Element};
use super::geometry::{EdgeInsets, UiPoint, UiRect, UiSize};
use super::layout::LayoutNode;
use super::paint::PaintCommand;
use super::popover::{Popover, PopoverRole, PopoverSide};
use super::scroll_area::ScrollArea;
use super::style::{Anchor, Style};
use super::theme::WidgetKind;
use super::toggle::check_mark;
use super::widgets::{text_paint, text_size, ElementId, UiWidget};

/// The side of a check mark and of a submenu's arrow in font sizes, which is the
/// height of a line of text.
const MARK_SIDE: f32 = 1.2;
/// The least space between a label and its shortcut, in font sizes.
const SHORTCUT_GAP: f32 = 2.0;
/// How strong a shortcut is beside its label.
const SHORTCUT_ALPHA: f32 = 0.6;
/// A submenu's arrow, in sides of the space it has.
const ARROW: [(f32, f32); 3] = [(0.4, 0.28), (0.66, 0.5), (0.4, 0.72)];

/// A menu, as a [`Popover`] beside the element it is a child of or
/// [`at`](Self::at) a point. The game decides whether it is open. It reads the
/// item the player picks as a click on that item, and closes the menu when
/// `Input::hud_close_requested` says so, which it does after a pick too.
///
/// The runtime opens and closes the submenus. The arrows move through the items,
/// Right and Left into a submenu and out of it. Enter picks an item, and Escape
/// closes one menu at a time.
///
/// ```ignore
/// // build_hud
/// button("Scene").id("scene").children(self.menu_open.then(|| {
///     Menu::new("scene-menu").items([
///         MenuItem::new("scene-save", "Save").shortcut("Ctrl+S"),
///         MenuItem::new("scene-recent", "Open recent").submenu(recent_scenes),
///         MenuItem::separator(),
///         MenuItem::new("scene-grid", "Show grid").checked(self.grid),
///         MenuItem::new("scene-undo", "Undo").disabled("There is nothing to undo"),
///     ]).build()
/// }))
///
/// // update
/// if input.hud_clicked("scene") {
///     self.menu_open = true;
/// }
/// if input.hud_clicked("scene-grid") {
///     self.grid = !self.grid;
/// }
/// if input.hud_close_requested("scene-menu") {
///     self.menu_open = false;
/// }
/// ```
#[derive(Clone, Debug)]
pub struct Menu {
    id: ElementId,
    popover: Popover,
    items: Vec<MenuItem>,
}

impl Menu {
    pub fn new(id: impl Into<ElementId>) -> Self {
        let id = id.into();
        Self {
            popover: Popover::new(id.clone()).role(PopoverRole::Menu),
            id,
            items: Vec::new(),
        }
    }

    /// Adds `items` after those the menu has.
    pub fn items(mut self, items: impl IntoIterator<Item = MenuItem>) -> Self {
        self.items.extend(items);
        self
    }

    /// Opens it at `point` in place of beside its element, as
    /// [`Popover::at`] does.
    pub fn at(mut self, point: UiPoint) -> Self {
        self.popover = self.popover.at(point);
        self
    }

    /// The menu as an element, to add to the one it opens from.
    pub fn build(self) -> Element {
        let marks = self.items.iter().any(|item| item.checked.is_some());
        let items = self.items.into_iter().map(|item| item.build(marks));
        // It scrolls when the view is too low for all the items.
        let list = ScrollArea::new(format!("{}-items", self.id.as_str()))
            .build()
            .children(items);
        self.popover.build().child(list)
    }
}

/// One line of a [`Menu`].
#[derive(Clone, Debug)]
pub struct MenuItem {
    /// `None` for a separator.
    id: Option<ElementId>,
    label: String,
    shortcut: String,
    checked: Option<bool>,
    disabled: Option<String>,
    submenu: Vec<MenuItem>,
}

impl MenuItem {
    /// An item the player picks with a click on it, which is reported for `id`.
    pub fn new(id: impl Into<ElementId>, label: impl Into<String>) -> Self {
        Self {
            id: Some(id.into()),
            label: label.into(),
            shortcut: String::new(),
            checked: None,
            disabled: None,
            submenu: Vec::new(),
        }
    }

    /// A line between the items before it and those after it.
    pub fn separator() -> Self {
        Self {
            id: None,
            ..Self::new("", "")
        }
    }

    /// The shortcut to show at the end of the item. It is only text: the game
    /// binds the keys itself.
    pub fn shortcut(mut self, keys: impl Into<String>) -> Self {
        self.shortcut = keys.into();
        self
    }

    /// Makes the item an option that is on or off, with a check mark while it is
    /// on. The game holds the value and changes it when the item is clicked.
    pub fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }

    /// Keeps the player from picking the item, and shows `reason` in a tooltip.
    pub fn disabled(mut self, reason: impl Into<String>) -> Self {
        self.disabled = Some(reason.into());
        self
    }

    /// Opens a menu of `items` beside the item in place of picking it.
    pub fn submenu(mut self, items: impl IntoIterator<Item = MenuItem>) -> Self {
        self.submenu.extend(items);
        self
    }

    /// `marks` says whether any item of its menu has room for a check mark.
    fn build(self, marks: bool) -> Element {
        let Some(id) = self.id else {
            return Element::new(SeparatorWidget).kind(WidgetKind::MenuSeparator);
        };
        let submenu = (!self.submenu.is_empty()).then(|| {
            let id = ElementId::new(format!("{}-submenu", id.as_str()));
            let popover = Popover::new(id.clone())
                .side(PopoverSide::Right)
                .role(PopoverRole::Submenu);
            Menu {
                id,
                popover,
                items: self.submenu,
            }
            .build()
        });
        let item = Element::new(MenuItemWidget {
            label: self.label,
            shortcut: self.shortcut,
            checked: self.checked == Some(true),
            marks,
            opens: submenu.is_some(),
        })
        .kind(WidgetKind::MenuItem)
        .id(id)
        .disabled(self.disabled.is_some())
        .children(submenu);
        match self.disabled {
            Some(reason) if !reason.is_empty() => item.tooltip(text(reason)),
            _ => item,
        }
    }
}

struct MenuItemWidget {
    label: String,
    shortcut: String,
    checked: bool,
    /// Whether the label leaves room for a check mark before it.
    marks: bool,
    /// Whether a submenu opens beside the item.
    opens: bool,
}

impl MenuItemWidget {
    /// The space before the label and after the shortcut.
    fn sides(&self, style: &Style) -> (f32, f32) {
        let side = style.font_size * MARK_SIDE;
        let space = |has: bool| if has { side + style.gap } else { 0.0 };
        (space(self.marks), space(self.opens))
    }
}

impl UiWidget for MenuItemWidget {
    fn content_size(&self, ui: &UiContext, style: &Style, max: UiSize) -> UiSize {
        let (before, after) = self.sides(style);
        let label = text_size(ui, style, &self.label, max.width);
        let mut width = before + label.width + after;
        if !self.shortcut.is_empty() {
            let shortcut = text_size(ui, style, &self.shortcut, max.width);
            width += style.font_size * SHORTCUT_GAP + shortcut.width;
        }
        UiSize::new(width, label.height.max(style.font_size * MARK_SIDE))
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        let (style, content) = (&node.style, node.content_rect);
        let color = style.text_color.with_alpha(style.opacity);
        let side = style.font_size * MARK_SIDE;
        let mark = |x: f32| {
            let top = content.center().y - side * 0.5;
            UiRect::from_min_size(UiPoint::new(x, top), UiSize::new(side, side))
        };
        if self.checked {
            commands.push(check_mark(mark(content.min.x), color));
        }
        if self.opens {
            let area = mark(content.max.x - side);
            commands.push(PaintCommand::FillPolygon {
                points: ARROW
                    .map(|(x, y)| UiPoint::new(area.min.x + x * side, area.min.y + y * side))
                    .to_vec(),
                color,
            });
        }
        let (before, after) = self.sides(style);
        let line = content.inset(EdgeInsets {
            left: before,
            right: after,
            ..EdgeInsets::ZERO
        });
        commands.push(text_paint(style, line, &self.label));
        if !self.shortcut.is_empty() {
            let mut quiet = style.clone();
            quiet.text_anchor = Anchor::CenterRight;
            quiet.opacity *= SHORTCUT_ALPHA;
            commands.push(text_paint(&quiet, line, &self.shortcut));
        }
    }
}

struct SeparatorWidget;

impl UiWidget for SeparatorWidget {
    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

#[cfg(test)]
mod tests;
