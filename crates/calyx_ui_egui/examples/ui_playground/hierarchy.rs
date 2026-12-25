//! A sample of a scene hierarchy: a tree of list rows that open, close, hide
//! their object and are chosen with the pointer, the keyboard or a gamepad.
//!
//! A click chooses one object. With Ctrl it adds or removes one, and with Shift it
//! chooses all up to it. Enter and A on a gamepad click the row with focus, and the
//! left and right triggers stand for Ctrl and Shift. Space adds or removes the row
//! too, Shift with an arrow key goes on to the next one, and Ctrl+A chooses all.
//!
//! The pointer drags an object with what is in it before, into or after another one.
//! It cannot while a search leaves objects out.

use std::collections::{BTreeSet, HashSet};
use std::ops::Range;

use calyx_ui::{
    column, container, icon_button, row, stack, AlignItems, Anchor, CornerRadius, DragPhase,
    EdgeInsets, Element, List, ScrollRequest, Theme, UiContext, UiCursor, UiFrame, UiKey,
    UiKeyboardEvent, UiLength,
};

use crate::design::{icon, option_look, quiet, quiet_look, CONTROL_HEIGHT, ROW_GAP};
use crate::pages::Held;

/// How far a child starts after its parent.
const INDENT: f32 = 16.0;
const ARROW: f32 = 12.0;
const LIST: &str = "objects";
/// The kind of value a row carries, which is the id of its object.
const OBJECT: &str = "object";
/// The part of a row at its top and at its bottom that stands for the place before or
/// after it.
const EDGE: f32 = 0.25;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Light,
    Camera,
    Solid,
}

impl Kind {
    pub fn icon(self) -> &'static str {
        match self {
            Self::Light => "sun",
            Self::Camera => "camera",
            Self::Solid => "cube",
        }
    }
}

/// An object of the scene. Its children follow it, one deeper.
#[derive(Clone, Copy)]
pub struct Object {
    /// Its place in the list at first, which it keeps. Several objects can have one name.
    pub id: usize,
    pub name: &'static str,
    pub kind: Kind,
    depth: usize,
}

/// How deep each object is, its name and its kind.
const OBJECTS: [(usize, &str, Kind); 24] = [
    (0, "Sun", Kind::Light),
    (0, "Sky", Kind::Light),
    (0, "Main Camera", Kind::Camera),
    (0, "Ground", Kind::Solid),
    (0, "Border", Kind::Solid),
    (1, "Northern Fence", Kind::Solid),
    (1, "Southern Fence", Kind::Solid),
    (0, "Trees", Kind::Solid),
    (1, "Oak 1", Kind::Solid),
    (1, "Oak 2", Kind::Solid),
    (1, "Oak 3", Kind::Solid),
    (0, "Crates", Kind::Solid),
    (1, "Crate Stack", Kind::Solid),
    (1, "Explosive Crate", Kind::Solid),
    (0, "Tank", Kind::Solid),
    (1, "Hull", Kind::Solid),
    (1, "Turret", Kind::Solid),
    (2, "Barrel", Kind::Solid),
    (0, "Spawn Points", Kind::Solid),
    (1, "Blue Team", Kind::Solid),
    (1, "Red Team, behind the crates at the road", Kind::Solid),
    (0, "Match Rules", Kind::Solid),
    (1, "Round Timer", Kind::Solid),
    (1, "Score Limit", Kind::Solid),
];
/// The objects whose children show at first.
const OPEN: [&str; 2] = ["Tank", "Turret"];

pub struct Hierarchy {
    objects: Vec<Object>,
    open: HashSet<usize>,
    hidden: HashSet<usize>,
    selected: BTreeSet<usize>,
    /// The object chosen last, which is one of the selected.
    active: usize,
    /// Where a range starts.
    anchor: usize,
    held: Held,
    /// The rows the pointer and focus are on, which show the button that hides.
    hovered: Option<usize>,
    focused: Option<usize>,
    /// The object that is dragged.
    dragged: Option<usize>,
    /// The object under it that takes it, and how far down its row the pointer is.
    over: Option<(usize, f32)>,
    /// The id of the object that gets focus next, and the row to scroll to for it.
    focus: Option<usize>,
    scroll: Option<usize>,
}

impl Default for Hierarchy {
    fn default() -> Self {
        let place = |name| OBJECTS.iter().position(|(_, object, _)| *object == name);
        let tank = place("Tank").unwrap_or(0);
        let objects = OBJECTS.into_iter().enumerate();
        let objects = objects.map(|(id, (depth, name, kind))| Object {
            id,
            name,
            kind,
            depth,
        });
        Self {
            objects: objects.collect(),
            open: OPEN.into_iter().filter_map(place).collect(),
            hidden: HashSet::new(),
            selected: BTreeSet::from([tank]),
            active: tank,
            anchor: tank,
            held: Held::default(),
            hovered: None,
            focused: None,
            dragged: None,
            over: None,
            focus: None,
            scroll: None,
        }
    }
}

fn row_id(object: usize) -> String {
    format!("object:{object}")
}

fn arrow_id(object: usize) -> String {
    format!("object:{object}:arrow")
}

fn eye_id(object: usize) -> String {
    format!("object:{object}:eye")
}

impl Hierarchy {
    /// The selected objects, the one chosen last first.
    pub fn selected(&self) -> Vec<Object> {
        let others = self.selected.iter().filter(|&&index| index != self.active);
        let indices = [&self.active].into_iter().chain(others);
        indices.map(|&index| self.objects[index]).collect()
    }

    pub fn hold(&mut self, held: Held) {
        self.held = held;
    }

    fn choose_only(&mut self, index: usize) {
        self.selected = BTreeSet::from([index]);
        (self.active, self.anchor) = (index, index);
    }

    /// Adds the object to the selection or takes it out. One always stays.
    fn choose_too(&mut self, index: usize) {
        if !self.selected.contains(&index) {
            self.selected.insert(index);
            self.active = index;
        } else if self.selected.len() > 1 {
            self.selected.remove(&index);
            if self.active == index {
                self.active = *self.selected.first().unwrap_or(&index);
            }
        }
        self.anchor = index;
    }

    /// Chooses the `rows` between where the range starts and the object.
    fn choose_up_to(&mut self, index: usize, rows: &[usize]) {
        let (first, last) = (index.min(self.anchor), index.max(self.anchor));
        let between = rows.iter().filter(|&&row| (first..=last).contains(&row));
        self.selected = between.copied().collect();
        self.active = index;
    }

    /// Adds an object after the others and selects it.
    pub fn create(&mut self, name: &'static str, kind: Kind) {
        let id = self.objects.len();
        self.objects.push(Object {
            id,
            name,
            kind,
            depth: 0,
        });
        self.choose_only(id);
        self.focus = Some(id);
    }

    /// Whether the object `name` or one around it is hidden.
    pub fn hides(&self, name: &str) -> bool {
        let place = self.objects.iter().position(|object| object.name == name);
        place.is_some_and(|index| self.is_hidden(index))
    }

    /// Hides the selected objects, or shows them when all are hidden.
    pub fn toggle_selected(&mut self) {
        let hides = !self
            .hidden
            .is_superset(&self.selected.iter().copied().collect());
        for &index in &self.selected {
            if hides {
                self.hidden.insert(index);
            } else {
                self.hidden.remove(&index);
            }
        }
    }

    fn toggle_hidden(&mut self, index: usize) {
        if !self.hidden.remove(&index) {
            self.hidden.insert(index);
        }
    }

    fn parent(&self, index: usize) -> Option<usize> {
        let depth = self.objects[index].depth;
        (0..index)
            .rev()
            .find(|&above| self.objects[above].depth < depth)
    }

    fn is_hidden(&self, index: usize) -> bool {
        let above = self
            .parent(index)
            .is_some_and(|parent| self.is_hidden(parent));
        above || self.hidden.contains(&index)
    }

    /// The object and those in it.
    fn branch(&self, index: usize) -> Range<usize> {
        let depth = self.objects[index].depth;
        let inside = self.objects[index + 1..].iter();
        let count = inside.take_while(|object| object.depth > depth).count();
        index..index + 1 + count
    }

    /// Moves the branch of the object `from` before, into or after the object `to`,
    /// for a drop `down` its row.
    fn move_branch(&mut self, from: usize, to: usize, down: f32) {
        let moved = self.branch(from);
        // A drag that begins and ends in one frame can end on a row in the dragged branch.
        if moved.contains(&to) {
            return;
        }
        let target = self.objects[to].depth;
        let (at, depth) = if down < EDGE {
            (to, target)
        } else if down > 1.0 - EDGE {
            (self.branch(to).end, target)
        } else {
            self.open.insert(to);
            (to + 1, target + 1)
        };
        let old_depth = self.objects[from].depth;
        for object in &mut self.objects[moved.clone()] {
            object.depth = object.depth - old_depth + depth;
        }
        // The old places in their new order.
        let is_kept = |place: &usize| !moved.contains(place);
        let before = (0..at).filter(is_kept);
        let after = (at..self.objects.len()).filter(is_kept);
        let order: Vec<_> = before.chain(moved.clone()).chain(after).collect();
        self.objects = order.iter().map(|&old| self.objects[old]).collect();
        let place = |old: usize| order.iter().position(|&it| it == old).unwrap_or(old);
        self.open = self.open.iter().copied().map(place).collect();
        self.hidden = self.hidden.iter().copied().map(place).collect();
        self.selected = self.selected.iter().copied().map(place).collect();
        (self.active, self.anchor) = (place(self.active), place(self.anchor));
    }

    fn has_children(&self, index: usize) -> bool {
        let next = self.objects.get(index + 1);
        next.is_some_and(|next| next.depth > self.objects[index].depth)
    }

    fn shows(&self, index: usize) -> bool {
        self.parent(index)
            .is_none_or(|parent| self.open.contains(&parent) && self.shows(parent))
    }

    /// The rows in the list: the open part of the tree, or what matches `query`.
    fn rows(&self, query: &str) -> Vec<usize> {
        let query = query.to_lowercase();
        let is_shown = |&index: &usize| {
            if query.is_empty() {
                self.shows(index)
            } else {
                self.objects[index].name.to_lowercase().contains(&query)
            }
        };
        (0..self.objects.len()).filter(is_shown).collect()
    }

    pub fn build(&self, ui: &UiContext, theme: &Theme, query: &str) -> Element {
        let rows = self.rows(query);
        let nothing = rows.is_empty().then(|| {
            let note = format!("No object matches \"{query}\"");
            quiet(theme, note).padding(EdgeInsets::all(theme.spacing.md))
        });
        let list = List::new(LIST, CONTROL_HEIGHT, rows.len())
            .gap(ROW_GAP)
            .build(ui, |place| self.marked_row(theme, rows[place], query))
            .width(UiLength::Fill)
            .height(UiLength::Fill);
        column()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .padding(EdgeInsets::all(theme.spacing.md))
            .child(nothing.unwrap_or(list))
    }

    /// The row with a line where the dragged object would go, before or after it.
    fn marked_row(&self, theme: &Theme, index: usize, query: &str) -> Element {
        let over = self.over.filter(|(over, _)| *over == index);
        let anchor = over.and_then(|(_, down)| {
            let after = (down > 1.0 - EDGE).then_some(Anchor::BottomLeft);
            after.or((down < EDGE).then_some(Anchor::TopLeft))
        });
        let line = anchor.map(|anchor| {
            container()
                .anchor(anchor)
                .width(UiLength::Fill)
                .height(UiLength::Px(theme.borders.thick))
                .background(theme.colors.primary.color)
        });
        stack().child(self.row(theme, index, query)).children(line)
    }

    /// Whether the dragged object would go into the object `index`.
    fn takes_dragged(&self, index: usize) -> bool {
        let inside = EDGE..=1.0 - EDGE;
        self.over
            .is_some_and(|(over, down)| over == index && inside.contains(&down))
    }

    fn row(&self, theme: &Theme, index: usize, query: &str) -> Element {
        let object = self.objects[index];
        let is_selected = self.selected.contains(&index);
        let is_near = self.hovered == Some(index);
        let takes_dragged = self.takes_dragged(index);
        let in_dragged = self
            .dragged
            .is_some_and(|dragged| self.branch(dragged).contains(&index));
        let is_hidden = self.is_hidden(index);
        let muted = theme.colors.muted.on;
        let mark = if is_selected {
            theme.colors.primary.color
        } else {
            muted
        };
        let color = if is_hidden || in_dragged {
            theme.list_row.disabled.text
        } else {
            theme.colors.surface.on
        };
        let is_tree = query.is_empty();
        let arrow = if is_tree && self.has_children(index) {
            let name = if self.open.contains(&index) {
                "down"
            } else {
                "right"
            };
            icon_button(name)
                .id(arrow_id(object.id))
                .look(quiet_look(theme))
                .padding(EdgeInsets::ZERO)
        } else {
            container()
        };
        let shows_eye = is_hidden || is_near || self.focused == Some(index);
        let eye = shows_eye.then(|| {
            icon_button(if is_hidden { "hidden" } else { "eye" })
                .id(eye_id(object.id))
                .look(quiet_look(theme))
                .padding(EdgeInsets::all(3.0))
                .flex_shrink(0.0)
        });
        let depth = if is_tree { object.depth } else { 0 };
        let row = row()
            .id(row_id(object.id))
            .cursor(UiCursor::Hand)
            .look(option_look(
                theme,
                is_selected || takes_dragged,
                is_near || takes_dragged,
            ))
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .padding(EdgeInsets {
                left: theme.spacing.md + INDENT * depth as f32,
                right: theme.spacing.xs,
                ..EdgeInsets::ZERO
            })
            .gap(7.0)
            .align_items(AlignItems::Center)
            .radius(CornerRadius::all(theme.corners.sm))
            .children([
                arrow
                    .width(UiLength::Px(ARROW))
                    .height(UiLength::Px(ARROW))
                    .flex_shrink(0.0),
                icon(object.kind.icon(), 15.0, mark).flex_shrink(0.0),
                calyx_ui::text(object.name)
                    .text_color(color)
                    .width(UiLength::Fill),
            ])
            .children(eye);
        if !is_tree {
            return row;
        }
        let row = row.draggable(OBJECT, object.id.to_string());
        // Nothing goes into itself.
        if in_dragged {
            row
        } else {
            row.accept_drops([OBJECT])
        }
    }

    /// Follows the object the pointer drags, and moves it where it is dropped.
    fn update_drag(&mut self, frame: &UiFrame) {
        (self.dragged, self.over) = (None, None);
        let Some(drag) = frame.drag.as_ref().filter(|it| it.value.kind == OBJECT) else {
            return;
        };
        let mut objects = self.objects.iter();
        let dragged = objects.position(|object| object.id.to_string() == drag.value.value);
        let over = drag.target.as_ref().and_then(|target| {
            let mut objects = self.objects.iter();
            let index = objects.position(|object| row_id(object.id) == target.id.as_str())?;
            Some((index, target.at.y))
        });
        match (drag.phase, dragged, over) {
            (DragPhase::Moving, ..) => (self.dragged, self.over) = (dragged, over),
            (DragPhase::Dropped, Some(from), Some((to, down))) => self.move_branch(from, to, down),
            _ => {}
        }
    }

    pub fn update(&mut self, frame: &UiFrame, query: &str) {
        self.update_drag(frame);
        let rows = self.rows(query);
        let near = |has: fn(&calyx_ui::ElementResponse) -> bool| {
            let is_near = |&&index: &&usize| {
                let id = self.objects[index].id;
                let ids = [row_id(id), arrow_id(id), eye_id(id)];
                ids.into_iter().any(|id| has(&frame.response(id)))
            };
            rows.iter().find(is_near).copied()
        };
        self.hovered = near(|response| response.hovered);
        self.focused = near(|response| response.focus_visible);
        for (place, &index) in rows.iter().enumerate() {
            let id = self.objects[index].id;
            let has_children = self.has_children(index);
            let is_open = self.open.contains(&index);
            // A second press on a chosen object opens or closes it, so that A on a
            // gamepad does both.
            let pressed = frame.clicked(row_id(id));
            let mut toggles = frame.clicked(arrow_id(id));
            let keyboard = frame.response(row_id(id)).keyboard;
            let by_space = keyboard.contains(&UiKeyboardEvent::Key(UiKey::Space));
            if pressed && self.held.extends {
                self.choose_up_to(index, &rows);
            } else if pressed && (self.held.adds || by_space) {
                self.choose_too(index);
            } else if pressed {
                toggles |= self.selected.len() == 1 && self.active == index;
                self.choose_only(index);
            }
            if frame.clicked(eye_id(id)) {
                if self.selected.contains(&index) {
                    self.toggle_selected();
                } else {
                    self.toggle_hidden(index);
                }
            }
            for event in keyboard {
                let key = match event {
                    UiKeyboardEvent::Key(key) => key,
                    UiKeyboardEvent::SelectAll => {
                        self.selected = rows.iter().copied().collect();
                        self.active = index;
                        continue;
                    }
                    _ => continue,
                };
                let next = match key {
                    UiKey::ArrowDown => rows.get(place + 1).copied(),
                    UiKey::ArrowUp => place.checked_sub(1).map(|above| rows[above]),
                    UiKey::ArrowRight if has_children && !is_open => {
                        toggles = true;
                        None
                    }
                    UiKey::ArrowRight if has_children => rows.get(place + 1).copied(),
                    UiKey::ArrowLeft if has_children && is_open => {
                        toggles = true;
                        None
                    }
                    UiKey::ArrowLeft => self.parent(index),
                    _ => None,
                };
                let goes_on = matches!(key, UiKey::ArrowDown | UiKey::ArrowUp);
                if let Some(next) = next.filter(|_| goes_on && self.held.extends) {
                    self.choose_up_to(next, &rows);
                }
                let next = next.map(|next| self.objects[next].id);
                self.focus = next.or(self.focus);
            }
            if toggles && has_children && !self.open.remove(&index) {
                self.open.insert(index);
            }
        }
        // The list may not have built a row that is out of view.
        self.scroll = self.focus.and_then(|focus| {
            let rows = self.rows(query);
            rows.iter().position(|&row| self.objects[row].id == focus)
        });
    }

    /// The row that is to come into view, once.
    pub fn take_scroll(&mut self) -> Option<ScrollRequest> {
        let list = LIST.into();
        self.scroll.take().map(|row| ScrollRequest { list, row })
    }

    /// The element that is to have focus, once.
    pub fn take_focus(&mut self) -> Option<String> {
        self.focus.take().map(row_id)
    }
}
