use std::ops::{BitOr, BitOrAssign};

use calyx_engine::reflect::{NamedField, Reflect, StructInfo};
use calyx_engine::reflect_trait;
use calyx_engine::registries::Registries;
use calyx_engine::scene::SceneView;
use uuid::Uuid;

use super::inspector_ui::InspectorUi;
use super::slot::Slot;

/// How the inspector shows the values of some types. The inspector registry finds every
/// type that reflects this trait.
#[reflect_trait]
pub trait TypeInspector: Send + Sync {
    fn target_type_uuids(&self) -> Vec<Uuid>;

    /// Shows the fields of `value`. It runs once to build them and once to read what the
    /// user did, so it calls the same fields both times. Every change to the value goes
    /// through a field of `ui`, or is reported to it.
    fn show(&self, ui: &mut InspectorUi, ctx: &InspectorContext, value: &mut Slot);

    /// Whether the inspector lays out a field with its name itself, as one with fields
    /// under it does. The others only add the control beside the name.
    fn draws_own_rows(&self) -> bool {
        false
    }

    /// What the menu of a component of this type offers besides what each has.
    fn actions(&self) -> &'static [ComponentAction] {
        &[]
    }
}

/// An item in the menu of a component, which changes the component.
pub struct ComponentAction {
    pub name: &'static str,
    pub run: fn(&mut dyn Reflect),
}

/// What the fields of an inspector did to the value they edit this frame.
///
/// `changed` means the value was written. `drag_started` and `drag_stopped`
/// bracket an edit over several frames: a drag, or typing in a field that holds
/// keyboard focus. The inspector records one undo step for each, so a drag across many frames is undone at once.
#[must_use]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InspectorResponse {
    pub changed: bool,
    pub drag_started: bool,
    pub drag_stopped: bool,
}

impl InspectorResponse {
    /// Nothing happened.
    pub const NONE: Self = Self {
        changed: false,
        drag_started: false,
        drag_stopped: false,
    };

    /// A discrete edit: the value was written at once, in one frame.
    pub const CHANGED: Self = Self {
        changed: true,
        drag_started: false,
        drag_stopped: false,
    };

    #[cfg(test)]
    pub fn is_none(&self) -> bool {
        *self == Self::NONE
    }
}

impl BitOr for InspectorResponse {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        Self {
            changed: self.changed | rhs.changed,
            drag_started: self.drag_started | rhs.drag_started,
            drag_stopped: self.drag_stopped | rhs.drag_stopped,
        }
    }
}

impl BitOrAssign for InspectorResponse {
    fn bitor_assign(&mut self, rhs: Self) {
        *self = *self | rhs;
    }
}

#[derive(Copy, Clone)]
pub struct InspectorContext<'a> {
    pub assets: &'a Registries,
    pub scene: &'a SceneView<'a>,
    pub type_info: &'a StructInfo,
    /// The field of `type_info` that holds the value.
    pub field_name: Option<&'static str>,
}

impl<'a> InspectorContext<'a> {
    pub fn field(&self) -> Option<&'a NamedField> {
        self.type_info.field(self.field_name?)
    }
}
