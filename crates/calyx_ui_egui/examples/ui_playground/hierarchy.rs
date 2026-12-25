//! A sample of a scene hierarchy: a tree of list rows that open, close, hide
//! their object and are chosen with the pointer, the keyboard or a gamepad.
//!
//! A click chooses one object. With Ctrl it adds or removes one, and with Shift it
//! chooses all up to it. Enter and A on a gamepad click the row with focus, and the
//! left and right triggers stand for Ctrl and Shift. Space adds or removes the row
//! too, Shift with an arrow key goes on to the next one, and Ctrl+A chooses all.

use std::collections::{BTreeSet, HashSet};

use calyx_ui::{
    column, container, icon_button, row, AlignItems, CornerRadius, EdgeInsets, Element, ScrollArea,
    Theme, UiCursor, UiFrame, UiKey, UiKeyboardEvent, UiLength,
};

use crate::design::{icon, option_look, quiet, quiet_look, CONTROL_HEIGHT, ROW_GAP};
use crate::pages::Held;

/// How far a child starts after its parent.
const INDENT: f32 = 16.0;
const ARROW: f32 = 12.0;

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
    /// Its place in the list, which it keeps. Several objects can have one name.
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
    /// What gets focus next.
    focus: Option<String>,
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
            focus: None,
        }
    }
}

fn row_id(index: usize) -> String {
    format!("object:{index}")
}

fn arrow_id(index: usize) -> String {
    format!("object:{index}:arrow")
}

fn eye_id(index: usize) -> String {
    format!("object:{index}:eye")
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
        self.focus = Some(row_id(self.active));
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

    pub fn build(&self, theme: &Theme, query: &str) -> Element {
        let rows = self.rows(query);
        let nothing = rows.is_empty().then(|| {
            let note = format!("No object matches \"{query}\"");
            quiet(theme, note).padding(EdgeInsets::all(theme.spacing.md))
        });
        let list = column()
            .width(UiLength::Fill)
            .padding(EdgeInsets::all(theme.spacing.md))
            .gap(ROW_GAP)
            .children(rows.into_iter().map(|index| self.row(theme, index, query)))
            .children(nothing);
        ScrollArea::new("objects")
            .build()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .child(list)
    }

    fn row(&self, theme: &Theme, index: usize, query: &str) -> Element {
        let object = self.objects[index];
        let is_selected = self.selected.contains(&index);
        let is_near = self.hovered == Some(index);
        let is_hidden = self.is_hidden(index);
        let muted = theme.colors.muted.on;
        let mark = if is_selected {
            theme.colors.primary.color
        } else {
            muted
        };
        let color = if is_hidden {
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
                .id(arrow_id(index))
                .look(quiet_look(theme))
                .padding(EdgeInsets::ZERO)
        } else {
            container()
        };
        let shows_eye = is_hidden || is_near || self.focused == Some(index);
        let eye = shows_eye.then(|| {
            icon_button(if is_hidden { "hidden" } else { "eye" })
                .id(eye_id(index))
                .look(quiet_look(theme))
                .padding(EdgeInsets::all(3.0))
                .flex_shrink(0.0)
        });
        let depth = if is_tree { object.depth } else { 0 };
        row()
            .id(row_id(index))
            .cursor(UiCursor::Hand)
            .look(option_look(theme, is_selected, is_near))
            .width(UiLength::Fill)
            .height(UiLength::Px(CONTROL_HEIGHT))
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
            .children(eye)
    }

    pub fn update(&mut self, frame: &UiFrame, query: &str) {
        let rows = self.rows(query);
        let near = |has: fn(&calyx_ui::ElementResponse) -> bool| {
            let is_near = |&&index: &&usize| {
                let ids = [row_id(index), arrow_id(index), eye_id(index)];
                ids.into_iter().any(|id| has(&frame.response(id)))
            };
            rows.iter().find(is_near).copied()
        };
        self.hovered = near(|response| response.hovered);
        self.focused = near(|response| response.focus_visible);
        for (place, &index) in rows.iter().enumerate() {
            let has_children = self.has_children(index);
            let is_open = self.open.contains(&index);
            // A second press on a chosen object opens or closes it, so that A on a
            // gamepad does both.
            let pressed = frame.clicked(row_id(index));
            let mut toggles = frame.clicked(arrow_id(index));
            let keyboard = frame.response(row_id(index)).keyboard;
            let by_space = keyboard.contains(&UiKeyboardEvent::Key(UiKey::Space));
            if pressed && self.held.extends {
                self.choose_up_to(index, &rows);
            } else if pressed && (self.held.adds || by_space) {
                self.choose_too(index);
            } else if pressed {
                toggles |= self.selected.len() == 1 && self.active == index;
                self.choose_only(index);
            }
            if frame.clicked(eye_id(index)) {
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
                self.focus = next.map(row_id).or(self.focus.take());
            }
            if toggles && has_children && !self.open.remove(&index) {
                self.open.insert(index);
            }
        }
    }

    /// The element that is to have focus, once.
    pub fn take_focus(&mut self) -> Option<String> {
        self.focus.take()
    }
}
