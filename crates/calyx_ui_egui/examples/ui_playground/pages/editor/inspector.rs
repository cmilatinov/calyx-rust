//! The components of the selected objects, in sections that open and close. With
//! several objects it shows the components all of them have, with a dash for each
//! number that differs. A change goes to all of them.

use std::collections::{HashMap, HashSet};

use calyx_ui::{
    column, row, AlignItems, CornerRadius, EdgeInsets, Element, ScrollArea, Theme, UiCursor,
    UiFrame, UiLength,
};

use crate::combobox::{Choice, Comboboxes};
use crate::design::{
    caption, hairline, icon, property, row_look, strong, title, tool, CONTROL_HEIGHT, PANEL_MARGIN,
};
use crate::fields::{self, Fields, Number};
use crate::hierarchy::{Kind, Object};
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
    /// What the numbers start with, and the step they change by.
    Vector([&'static str; 3], f32),
    Number(&'static str, f32),
    Choice(&'static [Choice], &'static str),
}

struct Component {
    name: &'static str,
    is_open: bool,
    properties: Vec<(&'static str, Value)>,
}

impl Value {
    /// The numbers of the property `id`, if it has any.
    fn numbers(&self, id: &str) -> Vec<Number> {
        match self {
            Self::Vector(start, step) => fields::vector(id, *start, *step).into(),
            Self::Number(start, step) => vec![Number::new(id, start, *step)],
            Self::Choice(..) => Vec::new(),
        }
    }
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
        use Value::{Choice, Vector};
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
                ("Position", Vector(position, 0.05)),
                ("Rotation", Vector(rotation, 0.5)),
                ("Scale", Vector(["1", "1", "1"], 0.01)),
            ],
        )];
        components.extend(match (object.kind, object.name) {
            (Kind::Light, _) => vec![component(
                "Directional Light",
                vec![
                    ("Intensity", Value::Number("3.2", 0.02)),
                    ("Shadows", Choice(&SHADOWS, "Soft")),
                    ("Range", Value::Number("120.0", 0.5)),
                ],
            )],
            (Kind::Camera, _) => vec![component(
                "Camera",
                vec![
                    ("Field of view", Value::Number("55.0", 0.2)),
                    ("Near", Value::Number("0.1", 0.01)),
                    ("Far", Value::Number("500.0", 1.0)),
                    ("Follows", Choice(&OBJECTS, "Tank")),
                ],
            )],
            (_, "Tank") => vec![
                component(
                    "Rigid Body",
                    vec![
                        ("Type", Choice(&BODIES, "Dynamic")),
                        ("Mass", Value::Number("1.0", 0.02)),
                        ("Gravity scale", Value::Number("1.00", 0.01)),
                    ],
                ),
                component(
                    "Tank Controller",
                    vec![
                        ("Turret", Choice(&OBJECTS, "Turret")),
                        ("Move speed", Value::Number("8.0", 0.05)),
                        ("Reverse speed", Value::Number("5.0", 0.05)),
                        ("Acceleration", Value::Number("12.0", 0.05)),
                    ],
                ),
                component("Health", vec![]),
                component("Network Object", vec![]),
            ],
            (_, "Match Rules" | "Round Timer" | "Score Limit") => vec![component(
                "Match Rules",
                vec![
                    ("Round time", Value::Number("180", 1.0)),
                    ("Score limit", Value::Number("5", 1.0)),
                    ("Restart delay", Value::Number("3.0", 0.05)),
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

    /// The components of the first object that all of them have.
    fn shared(&self, objects: &[Object]) -> Vec<Component> {
        let has = |object: &Object, name| {
            let components = self.components(*object);
            components.iter().any(|component| component.name == name)
        };
        let mut shared = self.components(objects[0]);
        shared.retain(|component| objects.iter().all(|object| has(object, component.name)));
        shared
    }

    /// The numbers of a property in each of the objects.
    fn numbers_of(&self, objects: &[Object], component: &str, property: &str) -> Vec<Vec<Number>> {
        let numbers = |object: &Object| {
            let components = self.components(*object);
            let own = components.iter().find(|own| own.name == component)?;
            let (_, value) = own.properties.iter().find(|(name, _)| *name == property)?;
            let id = format!("{}:{property}", section_id(*object, own));
            Some(value.numbers(&id))
        };
        objects.iter().filter_map(numbers).collect()
    }

    /// What the objects have chosen for a property, or nothing when they differ.
    fn choice_of(
        &self,
        objects: &[Object],
        component: &Component,
        property: &str,
        start: &'static str,
    ) -> Option<&'static str> {
        let chosen = |object: &Object| {
            let id = format!("{}:{property}", section_id(*object, component));
            self.chosen.get(&id).copied().unwrap_or(start)
        };
        let first = chosen(&objects[0]);
        objects
            .iter()
            .all(|object| chosen(object) == first)
            .then_some(first)
    }

    fn is_open(&self, object: Object, component: &Component) -> bool {
        component.is_open != self.folded.contains(&section_id(object, component))
    }

    pub fn build(
        &self,
        theme: &Theme,
        objects: &[Object],
        fields: &Fields,
        lists: &Comboboxes,
        width: f32,
    ) -> Element {
        let spacing = theme.spacing;
        let object = objects[0];
        let around = EdgeInsets::symmetric(PANEL_MARGIN, spacing.lg);
        let is_one = objects.len() == 1;
        let name = if is_one {
            object.name.to_owned()
        } else {
            format!("{} objects selected", objects.len())
        };
        let several = (!is_one).then(|| caption(theme, names(objects)).width(UiLength::Fill));
        let more = lists.attach(theme, tool(theme, "more"), ACTIONS, &OBJECT_ACTIONS, "");
        let head = row()
            .width(UiLength::Fill)
            .padding(EdgeInsets {
                bottom: spacing.md,
                ..around
            })
            .gap(spacing.md)
            .align_items(AlignItems::Center)
            .children([
                icon(object.kind.icon(), 16.0, theme.colors.primary.color).flex_shrink(0.0),
                column()
                    .width(UiLength::Fill)
                    .child(title(theme, name).width(UiLength::Fill))
                    .children(several),
                more,
            ]);
        let name_width = if width < NARROW { 85.0 } else { 96.0 };
        let sections = self.shared(objects).into_iter().flat_map(|component| {
            let is_open = self.is_open(object, &component);
            let id = section_id(object, &component);
            let properties = component.properties.iter().filter(|_| is_open);
            let properties = properties.map(|(name, value)| {
                let id = format!("{id}:{name}");
                let numbers = || {
                    let all = self.numbers_of(objects, component.name, name);
                    let differs = |place: usize| {
                        let shown = |numbers: &Vec<Number>| fields.shown(&numbers[place]).parse();
                        let first: Result<f32, _> = shown(&all[0]);
                        all.iter().any(|numbers| shown(numbers) != first)
                    };
                    let own = all[0].iter().cloned().enumerate();
                    own.map(|(place, number)| number.mixed(differs(place)))
                        .collect::<Vec<_>>()
                };
                let control = match value {
                    Value::Vector(..) => fields.vector(theme, &numbers()),
                    Value::Number(..) => fields.number(theme, &numbers()[0]),
                    Value::Choice(choices, start) => {
                        let chosen = self.choice_of(objects, &component, name, start);
                        lists.field(theme, &id, choices, chosen.unwrap_or("-"))
                    }
                };
                property(theme, name, name_width, control)
            });
            let section = column()
                .width(UiLength::Fill)
                .padding(EdgeInsets::symmetric(PANEL_MARGIN, spacing.md))
                .gap(spacing.sm)
                .child(
                    section_head(theme, component.name, is_open)
                        .id(&*id)
                        .cursor(UiCursor::Hand),
                )
                .children(properties);
            [hairline(theme), section]
        });
        let add = column()
            .width(UiLength::Fill)
            .padding(EdgeInsets { top: 0.0, ..around })
            .child(lists.add(theme, ADD, &COMPONENTS, "Add component"));
        ScrollArea::new("inspector")
            .build()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .children([head, add])
            .children(sections)
    }

    pub fn update(
        &mut self,
        frame: &UiFrame,
        objects: &[Object],
        fields: &mut Fields,
        lists: &mut Comboboxes,
    ) -> Option<Asked> {
        let object = objects[0];
        for component in self.shared(objects) {
            let id = section_id(object, &component);
            for (name, value) in &component.properties {
                let all = self.numbers_of(objects, component.name, name);
                for (place, number) in all[0].iter().enumerate() {
                    if let Some(change) = fields.update_number(frame, number) {
                        for others in &all[1..] {
                            fields.apply(&others[place], change);
                        }
                    }
                }
                if let Value::Choice(choices, start) = value {
                    let id = format!("{id}:{name}");
                    let chosen = self.choice_of(objects, &component, name, start);
                    let chosen = chosen.unwrap_or_default();
                    if let Some(chosen) = lists.update(frame, &id, choices, chosen) {
                        self.chosen.extend(objects.iter().map(|object| {
                            let section = section_id(*object, &component);
                            (format!("{section}:{name}"), chosen)
                        }));
                    }
                }
            }
            if frame.clicked(&*id) {
                self.toggle(id);
            }
        }
        if let Some(added) = lists.update(frame, ADD, &COMPONENTS, "") {
            let has_it = |component: &Component| component.name == added;
            let lacks_it = |object: &&Object| !self.components(**object).iter().any(has_it);
            let new: Vec<_> = objects.iter().filter(lacks_it).collect();
            let is_new = !new.is_empty();
            self.added
                .extend(new.iter().map(|object| (object.name, added)));
            return is_new.then_some(Asked::Added(added));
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

/// The names of the objects, two of them at most.
pub fn names(objects: &[Object]) -> String {
    match objects {
        [one] => one.name.to_owned(),
        [one, other] => format!("{} and {}", one.name, other.name),
        [one, other, more @ ..] => format!("{}, {} and {} more", one.name, other.name, more.len()),
        [] => String::new(),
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
        .look(row_look(theme))
        .radius(CornerRadius::all(theme.corners.sm))
        .children([
            icon(arrow, 12.0, theme.colors.muted.on),
            strong(theme, name),
        ])
}
