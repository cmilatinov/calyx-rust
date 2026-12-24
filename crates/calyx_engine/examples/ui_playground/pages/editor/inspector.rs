//! The components of the chosen object, in sections that open and close.

use std::collections::{HashMap, HashSet};

use calyx_engine::ui::{
    column, row, AlignItems, CornerRadius, EdgeInsets, Element, ScrollArea, Theme, UiFrame,
    UiLength,
};

use super::hierarchy::{Kind, Object};
use crate::combobox::{Choice, Comboboxes};
use crate::design::{hairline, icon, property, strong, title, tool, CONTROL_HEIGHT};
use crate::fields::Fields;
use crate::pages::samples::{COMPONENTS, MATERIALS, OBJECTS};

const ACTIONS: &str = "inspector-actions";
const ADD: &str = "inspector-add";
const HIDE: &str = "Hide or show";
const FOLD: &str = "Fold every section";
const OBJECT_ACTIONS: [Choice; 2] = [Choice::new(HIDE), Choice::new(FOLD)];

const BODIES: [Choice; 3] = [
    Choice::new("Dynamic"),
    Choice::new("Fixed"),
    Choice::new("Kinematic"),
];
const SHADOWS: [Choice; 3] = [
    Choice::new("None"),
    Choice::new("Hard"),
    Choice::new("Soft"),
];
const SHAPES: [Choice; 4] = [
    Choice::new("Box"),
    Choice::new("Sphere"),
    Choice::new("Capsule"),
    Choice::new("Mesh"),
];

/// The width under which the names of the properties take less room.
const NARROW: f32 = 290.0;

enum Value {
    Vector([&'static str; 3]),
    Number(&'static str),
    Choice(&'static [Choice], &'static str),
}

struct Component {
    name: &'static str,
    is_open: bool,
    properties: Vec<(&'static str, Value)>,
}

fn component(name: &'static str, properties: Vec<(&'static str, Value)>) -> Component {
    let is_open = !properties.is_empty();
    Component {
        name,
        is_open,
        properties,
    }
}

/// What the player changed in the Inspector.
#[derive(Default)]
pub struct Inspector {
    /// The sections that are not as they were at first.
    folded: HashSet<String>,
    chosen: HashMap<String, &'static str>,
    /// The components added to an object, by its name.
    added: Vec<(&'static str, &'static str)>,
}

/// What the player asked for that is not the Inspector's to do.
pub enum Asked {
    HideObject,
    Added(&'static str),
}

impl Inspector {
    fn components(&self, object: Object) -> Vec<Component> {
        use Value::{Choice, Number, Vector};
        let position = match object.name {
            "Tank" => ["0.0", "0.0", "4.5"],
            "Main Camera" => ["-6.0", "9.5", "-8.0"],
            "Sun" => ["0.0", "20.0", "0.0"],
            _ => ["0.0", "0.0", "0.0"],
        };
        let rotation = match object.name {
            "Tank" => ["0", "90", "0"],
            "Main Camera" => ["35", "45", "0"],
            "Sun" => ["50", "-30", "0"],
            _ => ["0", "0", "0"],
        };
        let mut components = vec![component(
            "Transform",
            vec![
                ("Position", Vector(position)),
                ("Rotation", Vector(rotation)),
                ("Scale", Vector(["1", "1", "1"])),
            ],
        )];
        components.extend(match (object.kind, object.name) {
            (Kind::Light, _) => vec![component(
                "Directional Light",
                vec![
                    ("Intensity", Number("3.2")),
                    ("Shadows", Choice(&SHADOWS, "Soft")),
                    ("Range", Number("120.0")),
                ],
            )],
            (Kind::Camera, _) => vec![component(
                "Camera",
                vec![
                    ("Field of view", Number("55.0")),
                    ("Near", Number("0.1")),
                    ("Far", Number("500.0")),
                    ("Follows", Choice(&OBJECTS, "Tank")),
                ],
            )],
            (_, "Tank") => vec![
                component(
                    "Rigid Body",
                    vec![
                        ("Type", Choice(&BODIES, "Dynamic")),
                        ("Mass", Number("1.0")),
                        ("Gravity scale", Number("1.00")),
                    ],
                ),
                component(
                    "Tank Controller",
                    vec![
                        ("Turret", Choice(&OBJECTS, "Turret")),
                        ("Move speed", Number("8.0")),
                        ("Reverse speed", Number("5.0")),
                        ("Acceleration", Number("12.0")),
                    ],
                ),
                component("Health", vec![]),
                component("Network Object", vec![]),
            ],
            (_, "Match Rules" | "Round Timer" | "Score Limit") => vec![component(
                "Match Rules",
                vec![
                    ("Round time", Number("180")),
                    ("Score limit", Number("5")),
                    ("Restart delay", Number("3.0")),
                ],
            )],
            _ => vec![
                component("Mesh", vec![("Material", Choice(&MATERIALS, "player_1"))]),
                component("Collider", vec![("Shape", Choice(&SHAPES, "Box"))]),
            ],
        });
        let added = self.added.iter().filter(|(name, _)| *name == object.name);
        components.extend(added.map(|(_, name)| component(name, vec![])));
        components
    }

    fn is_open(&self, object: Object, component: &Component) -> bool {
        component.is_open != self.folded.contains(&section_id(object, component))
    }

    pub fn build(
        &self,
        theme: &Theme,
        object: Object,
        fields: &Fields,
        lists: &Comboboxes,
        width: f32,
    ) -> Element {
        let spacing = theme.spacing;
        let around = EdgeInsets::symmetric(14.0, spacing.lg);
        let more = lists.attach(theme, tool(theme, "more"), ACTIONS, &OBJECT_ACTIONS, "");
        let head = row()
            .width(UiLength::Fill)
            .padding(around)
            .gap(spacing.md)
            .align_items(AlignItems::Center)
            .children([
                icon(object.kind.icon(), 16.0, theme.colors.primary.color).flex_shrink(0.0),
                title(theme, object.name).width(UiLength::Fill),
                more,
            ]);
        let name_width = if width < NARROW { 78.0 } else { 96.0 };
        let sections = self.components(object).into_iter().flat_map(|component| {
            let is_open = self.is_open(object, &component);
            let id = section_id(object, &component);
            let properties = component.properties.iter().filter(|_| is_open);
            let properties = properties.map(|(name, value)| {
                let id = format!("{id}:{name}");
                let control = match value {
                    Value::Vector(start) => fields.vector(theme, &id, *start),
                    Value::Number(start) => fields.number(theme, &id, None, start),
                    Value::Choice(choices, start) => {
                        let chosen = self.chosen.get(&id).unwrap_or(start);
                        lists.field(theme, &id, choices, chosen)
                    }
                };
                property(theme, name, name_width, control)
            });
            let section = column()
                .width(UiLength::Fill)
                .padding(EdgeInsets::symmetric(14.0, spacing.md))
                .gap(spacing.sm)
                .child(section_head(theme, component.name, is_open).id(&*id))
                .children(properties);
            [hairline(theme), section]
        });
        let add = column()
            .width(UiLength::Fill)
            .padding(around)
            .child(lists.add(theme, ADD, &COMPONENTS, "Add component"));
        ScrollArea::new("inspector")
            .build()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .child(head)
            .children(sections)
            .children([hairline(theme), add])
    }

    pub fn update(
        &mut self,
        frame: &UiFrame,
        object: Object,
        lists: &mut Comboboxes,
    ) -> Option<Asked> {
        for component in self.components(object) {
            let id = section_id(object, &component);
            for (name, value) in &component.properties {
                if let Value::Choice(choices, start) = value {
                    let id = format!("{id}:{name}");
                    let chosen = self.chosen.get(&id).unwrap_or(start);
                    if let Some(chosen) = lists.update(frame, &id, choices, chosen) {
                        self.chosen.insert(id, chosen);
                    }
                }
            }
            if frame.clicked(&*id) {
                self.toggle(id);
            }
        }
        if let Some(added) = lists.update(frame, ADD, &COMPONENTS, "") {
            let has_it = |component: &Component| component.name == added;
            if self.components(object).iter().any(has_it) {
                return None;
            }
            self.added.push((object.name, added));
            return Some(Asked::Added(added));
        }
        match lists.update(frame, ACTIONS, &OBJECT_ACTIONS, "")? {
            HIDE => return Some(Asked::HideObject),
            _ => {
                for component in self.components(object) {
                    if self.is_open(object, &component) {
                        self.toggle(section_id(object, &component));
                    }
                }
            }
        }
        None
    }

    fn toggle(&mut self, section: String) {
        if !self.folded.remove(&section) {
            self.folded.insert(section);
        }
    }
}

fn section_id(object: Object, component: &Component) -> String {
    format!("{}:{}", object.name, component.name)
}

/// The name of a section with an arrow that says whether it is open. Its box
/// reaches a little past the content, so that hover and focus have room.
fn section_head(theme: &Theme, name: &str, is_open: bool) -> Element {
    let room = theme.spacing.xs;
    let arrow = if is_open { "down" } else { "right" };
    row()
        .width(UiLength::Fill)
        .height(UiLength::Px(CONTROL_HEIGHT))
        .margin(EdgeInsets::symmetric(-room, 0.0))
        .padding(EdgeInsets::symmetric(room, 0.0))
        .gap(7.0)
        .align_items(AlignItems::Center)
        .look(theme.list_row)
        .radius(CornerRadius::all(theme.corners.sm))
        .children([
            icon(arrow, 12.0, theme.colors.muted.on),
            strong(theme, name),
        ])
}
