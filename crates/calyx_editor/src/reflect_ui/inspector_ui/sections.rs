//! How the inspector lays out its fields: beside their names, in sections that open and
//! close, and in lists whose elements can be moved and removed.

use calyx_engine::ui::{
    column, row, sized_box, text, AlignItems, Anchor, CornerRadius, EdgeInsets, Element, Menu,
    MenuItem, Theme, UiContext, UiCursor, UiLength, UiPoint,
};

use super::{InspectorUi, InspectorView};
use crate::ui::theme::{
    caption, check_box, icon, option_room, quiet, quiet_look, row_look, strong, tool,
    CONTROL_HEIGHT, DROP_MARK, FIELD_INDENT, FOLD_ARROW, PANEL_MARGIN, POPUP_MOTION, REMOVE_WIDTH,
    SECTION_GAP, SHORTEST_NAME,
};

/// The head of the section of a component.
#[derive(Default)]
pub struct SectionHead<'a> {
    pub name: &'a str,
    /// Whether the switch in the head is on, or `None` for a head without one.
    pub enabled: Option<bool>,
    pub pinned: bool,
    /// The items of the menu that a right click opens.
    pub menu: Vec<&'a str>,
}

/// What the user did to the head of a section.
#[derive(Default)]
pub struct SectionResponse {
    pub enabled: Option<bool>,
    /// The place of the menu item they picked.
    pub picked: Option<usize>,
}

/// A change to the elements of a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementEdit {
    /// Appends a default element.
    Add,
    /// Removes the element at this index.
    Remove(usize),
    /// Moves the element at `from`, so that it ends up at `to`.
    Move { from: usize, to: usize },
}

/// The name of a list element, by which the user drags it.
pub(super) struct Handle {
    list: String,
    index: usize,
}

impl InspectorUi<'_> {
    /// The value at hand as a section over the width of the inspector.
    pub fn section(&mut self, head: SectionHead, body: impl FnOnce(&mut Self)) -> SectionResponse {
        let is_off = head.enabled == Some(false);
        let is_open = self.is_open();
        let fields = self.elements_of(|ui| {
            if is_open {
                ui.disabled_if(is_off, body);
            }
        });
        let id = self.id().to_owned();
        let (switch, menu) = (self.part("enabled"), self.part("menu"));
        let item = |index: usize| format!("{menu}:{index}");
        let items = head.menu.len();
        self.add(|ui, view| {
            let theme = ui.theme();
            let room = theme.spacing.xs;
            let name = strong(theme, head.name).width(UiLength::Fill);
            let name = if is_off {
                name.text_color(theme.colors.muted.on)
            } else {
                name
            };
            let toggle = head
                .enabled
                .map(|on| option_room(theme, check_box("", on).id(&*switch)));
            let pin = head
                .pinned
                .then(|| icon("pin", FOLD_ARROW, theme.colors.muted.on).flex_shrink(0.0));
            let items = head.menu.iter().enumerate();
            let items = items.map(|(index, name)| MenuItem::new(item(index), *name));
            let menu = view.popup(&menu).map(|at| {
                let menu = Menu::new(&*menu).at(at).items(items).build();
                menu.enter(POPUP_MOTION).leave(POPUP_MOTION)
            });
            let head = row()
                .id(&*id)
                .width(UiLength::Fill)
                .height(UiLength::Px(CONTROL_HEIGHT))
                .margin(EdgeInsets::symmetric(-room, 0.0))
                .padding(EdgeInsets::symmetric(room, 0.0))
                .gap(SECTION_GAP)
                .align_items(AlignItems::Center)
                .look(row_look(theme))
                .radius(CornerRadius::all(theme.corners.sm))
                .cursor(UiCursor::Hand)
                .child(arrow(theme, is_open))
                .children(toggle)
                .child(name)
                .children(pin)
                .children(menu);
            column()
                .width(UiLength::Fill)
                .flex_shrink(0.0)
                .padding(EdgeInsets::symmetric(PANEL_MARGIN, theme.spacing.md))
                .gap(theme.spacing.sm)
                .child(head)
                .children(fields)
        });

        let mut response = SectionResponse::default();
        let Some(frame) = self.frame() else {
            return response;
        };
        if frame.clicked(&*id) {
            self.open(!is_open);
        }
        if frame.clicked(&*switch) {
            response.enabled = head.enabled.map(|on| !on);
        }
        response.picked = (0..items).find(|index| frame.clicked(item(*index)));
        if let Some(at) = frame.right_clicked(&*id).filter(|_| items > 0) {
            if let Some(view) = self.view_mut() {
                view.open_popup(menu.clone(), at);
            }
        }
        if frame.close_requested(&*menu) {
            if let Some(view) = self.view_mut() {
                view.close_popup();
            }
        }
        response
    }

    /// The value at hand as its name with the control beside it that `show` adds.
    pub fn row(&mut self, show: impl FnOnce(&mut Self)) {
        let handle = self.handle.take();
        let control = self.elements_of(show);
        let is_wide = std::mem::take(&mut self.is_wide);
        let (label, indent, part) = (self.label().to_owned(), self.indent, self.part("name"));
        self.add(|ui, view| {
            let name = text(&*label).text_color(ui.theme().colors.muted.on);
            let name = match is_wide {
                true => name
                    .width(UiLength::Fill)
                    .height(UiLength::Px(CONTROL_HEIGHT))
                    .text_anchor(Anchor::CenterLeft),
                false => name_cell(ui, view, &label, name, indent),
            };
            let name = drag_by(name, handle, &part);
            match is_wide {
                true => {
                    let gap = ui.theme().spacing.md;
                    let controls = row().width(UiLength::Fill).gap(gap).children(control);
                    column().width(UiLength::Fill).child(name).child(controls)
                }
                false => beside(ui.theme(), name, control),
            }
        });
    }

    /// Quiet text in place of a field.
    pub fn note(&mut self, value: &str) {
        self.add(|ui, _| {
            quiet(ui.theme(), value)
                .width(UiLength::Fill)
                .height(UiLength::Px(CONTROL_HEIGHT))
                .text_anchor(Anchor::CenterLeft)
        });
    }

    /// The fields that `body` adds, under the heading `name`. It can be closed, and their
    /// ids do not tell of it.
    pub fn group(&mut self, name: &str, body: impl FnOnce(&mut Self)) {
        let outside = self.id().to_owned();
        self.value(&format!("group:{name}"), name, |ui| {
            ui.fold(
                |_| {},
                |ui| {
                    let group = std::mem::replace(&mut ui.id, outside);
                    body(ui);
                    ui.id = group;
                },
            );
        });
    }

    /// The control that `show` adds for the value `name` inside the one at hand.
    pub fn named(&mut self, name: &str, show: impl FnOnce(&mut Self)) {
        self.value(name, name, |ui| ui.row(show));
    }

    /// The value at hand as its name with a control beside it and the fields of `body`
    /// under both. A click on the name closes and opens these.
    pub fn fold(&mut self, control: impl FnOnce(&mut Self), body: impl FnOnce(&mut Self)) {
        let handle = self.handle.take();
        let is_open = self.is_open();
        let control = self.elements_of(control);
        self.indent += FIELD_INDENT;
        let fields = self.elements_of(|ui| {
            if is_open {
                body(ui);
            }
        });
        self.indent -= FIELD_INDENT;
        let (label, indent, id) = (self.label().to_owned(), self.indent, self.part("fold"));
        self.add(|ui, view| {
            let theme = ui.theme();
            let room = theme.spacing.xs;
            let taken = FOLD_ARROW + theme.spacing.xs;
            let name = name_cell(ui, view, &label, text(&*label), indent + taken);
            let name = row()
                .id(&*id)
                .height(UiLength::Px(CONTROL_HEIGHT))
                .flex_shrink(0.0)
                .margin(EdgeInsets::symmetric(-room, 0.0))
                .padding(EdgeInsets::symmetric(room, 0.0))
                .gap(theme.spacing.xs)
                .align_items(AlignItems::Center)
                .look(row_look(theme))
                .radius(CornerRadius::all(theme.corners.sm))
                .cursor(UiCursor::Hand)
                .children([arrow(theme, is_open), name]);
            let name = drag_by(name, handle, &id);
            let fields = (!fields.is_empty()).then(|| {
                column()
                    .width(UiLength::Fill)
                    .padding(EdgeInsets {
                        left: FIELD_INDENT,
                        ..EdgeInsets::ZERO
                    })
                    .gap(theme.spacing.sm)
                    .children(fields)
            });
            column()
                .width(UiLength::Fill)
                .gap(theme.spacing.sm)
                .child(beside(theme, name, control))
                .children(fields)
        });
        if self.frame().is_some_and(|frame| frame.clicked(&*id)) {
            self.open(!is_open);
        }
    }

    /// How many elements the list at hand has, and the button that adds one. Returns
    /// whether the user pressed it.
    pub fn list_tools(&mut self, count: usize, can_add: bool) -> bool {
        let (add, disabled) = (self.part("add"), self.disabled);
        self.add(|ui, _| {
            let theme = ui.theme();
            row()
                .width(UiLength::Fill)
                .align_items(AlignItems::Center)
                .child(
                    caption(theme, count.to_string())
                        .width(UiLength::Fill)
                        .text_anchor(Anchor::CenterRight),
                )
                .children(can_add.then(|| tool(theme, "plus").id(&*add).disabled(disabled)))
        });
        self.frame().is_some_and(|frame| frame.clicked(&*add))
    }

    /// The value at hand as a list, whose elements `show` adds and `new` makes. They are
    /// named by `element` and their number.
    pub fn list<T>(
        &mut self,
        items: &mut Vec<T>,
        element: &str,
        new: impl FnOnce() -> T,
        mut show: impl FnMut(&mut Self, &mut T),
    ) {
        let count = items.len();
        let (mut added, mut edit) = (false, None);
        self.fold(
            |ui| added = ui.list_tools(count, true),
            |ui| {
                for (index, item) in items.iter_mut().enumerate() {
                    let label = format!("{element} {}", index + 1);
                    let asked = ui.list_element(index, &label, |ui| show(ui, item));
                    edit = edit.or(asked);
                }
            },
        );
        match edit.or(added.then_some(ElementEdit::Add)) {
            None => return,
            Some(ElementEdit::Add) => items.push(new()),
            Some(ElementEdit::Remove(index)) => {
                items.remove(index);
            }
            Some(ElementEdit::Move { from, to }) if from < count => {
                let item = items.remove(from);
                items.insert(to, item);
            }
            Some(ElementEdit::Move { .. }) => return,
        }
        self.report_change();
    }

    /// The element at `index` of the list at hand, which `show` adds as one row or
    /// section. Returns the change to the list that the user asked for with it.
    pub fn list_element(
        &mut self,
        index: usize,
        label: &str,
        show: impl FnOnce(&mut Self),
    ) -> Option<ElementEdit> {
        let list = self.id().to_owned();
        self.value(&index.to_string(), label, |ui| {
            let (id, remove) = (ui.part("element"), ui.part("remove"));
            let disabled = ui.disabled;
            if !disabled {
                let list = list.clone();
                ui.handle = Some(Handle { list, index });
            }
            let fields = ui.elements_of(show);
            ui.handle = None;
            ui.add(|ui, view| {
                let theme = ui.theme();
                let mark = view.drop_mark.as_ref();
                let after = mark
                    .filter(|(over, _)| *over == id)
                    .map(|(_, after)| *after);
                let side = UiLength::Px(REMOVE_WIDTH);
                let remove = tool(theme, "close")
                    .id(&*remove)
                    .look(quiet_look(theme))
                    .width(side)
                    .margin(EdgeInsets {
                        right: -theme.spacing.sm,
                        ..EdgeInsets::ZERO
                    })
                    .flex_shrink(0.0)
                    .disabled(disabled);
                let content = row()
                    .width(UiLength::Fill)
                    .gap(theme.spacing.xs)
                    .child(column().width(UiLength::Fill).children(fields))
                    .child(remove);
                column()
                    .id(id)
                    .accept_drops([list.as_str()])
                    .width(UiLength::Fill)
                    .children((after == Some(false)).then(|| drop_mark(theme, false)))
                    .child(content)
                    .children((after == Some(true)).then(|| drop_mark(theme, true)))
            });
            ui.element_edit(index)
        })
    }

    /// What the user did to the list with the element at hand, the one at `index`.
    fn element_edit(&mut self, index: usize) -> Option<ElementEdit> {
        let frame = self.frame()?;
        let id = self.part("element");
        let is_after = |at: UiPoint| at.y >= 0.5;
        if let Some((_, at)) = frame.dragged_over(&*id) {
            if let Some(view) = self.view_mut() {
                view.drop_mark = Some((id.clone(), is_after(at)));
            }
        }
        if let Some((dragged, at)) = frame.dropped_on(&*id) {
            let from: usize = dragged.value.parse().ok()?;
            let gap = index + usize::from(is_after(at));
            // The element leaves its own place first.
            let to = if from < gap { gap - 1 } else { gap };
            return (from != to).then_some(ElementEdit::Move { from, to });
        }
        let removed = frame.clicked(self.part("remove"));
        removed.then_some(ElementEdit::Remove(index))
    }

    /// Where the value at hand is in the inspected thing.
    fn place(&self) -> String {
        self.id[self.owner..].to_owned()
    }

    /// Whether the section of the value at hand is open.
    pub fn is_open(&self) -> bool {
        !self.view().closed.contains(&self.id[self.owner..])
    }

    fn open(&mut self, open: bool) {
        let place = self.place();
        if let Some(view) = self.view_mut() {
            if open {
                view.closed.remove(&place);
            } else {
                view.closed.insert(place);
            }
        }
    }
}

fn arrow(theme: &Theme, is_open: bool) -> Element {
    let name = if is_open { "down" } else { "right" };
    icon(name, FOLD_ARROW, theme.colors.muted.on).flex_shrink(0.0)
}

/// `name` in the column of the names, `taken` narrower than that. A tooltip has all of
/// a `label` that is too long for it.
fn name_cell(
    ui: &UiContext,
    view: &InspectorView,
    label: &str,
    name: Element,
    taken: f32,
) -> Element {
    let style = ui.theme().text.body;
    let width = (view.name_width() - taken).max(SHORTEST_NAME);
    let is_cut = ui.measure_text(style.font, style.size, label).width > width;
    let name = name
        .width(UiLength::Px(width))
        .height(UiLength::Px(CONTROL_HEIGHT))
        .flex_shrink(0.0)
        .text_anchor(Anchor::CenterLeft);
    match is_cut {
        true => name.tooltip(text(label)),
        false => name,
    }
}

/// `name` as what the user drags the list element of `handle` by.
fn drag_by(name: Element, handle: Option<Handle>, id: &str) -> Element {
    match handle {
        Some(Handle { list, index }) => name.id(id).draggable(list, index.to_string()),
        None => name,
    }
}

fn beside(theme: &Theme, name: Element, control: Vec<Element>) -> Element {
    row()
        .width(UiLength::Fill)
        .gap(theme.spacing.md)
        .child(name)
        .children(control)
}

/// A line where a dragged element goes. It takes no space.
fn drop_mark(theme: &Theme, after: bool) -> Element {
    let away = -DROP_MARK;
    sized_box()
        .width(UiLength::Fill)
        .height(UiLength::Px(DROP_MARK))
        .margin(EdgeInsets {
            top: if after { 0.0 } else { away },
            bottom: if after { away } else { 0.0 },
            ..EdgeInsets::ZERO
        })
        .background(theme.colors.ring)
}
