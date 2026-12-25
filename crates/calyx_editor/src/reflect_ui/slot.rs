//! A reflected value on its way through the inspector.

use calyx_engine::reflect::{NamedField, Reflect};

/// A value the inspector shows. It can change only while the inspector reads what the
/// user did, not while it builds the elements.
pub enum Slot<'a> {
    Shown(&'a dyn Reflect),
    Edited(&'a mut dyn Reflect),
}

impl Slot<'_> {
    pub fn get(&self) -> &dyn Reflect {
        match self {
            Self::Shown(value) => *value,
            Self::Edited(value) => &**value,
        }
    }

    /// The value itself, while it can change.
    pub fn edited(&mut self) -> Option<&mut dyn Reflect> {
        match self {
            Self::Shown(_) => None,
            Self::Edited(value) => Some(&mut **value),
        }
    }

    /// Runs `show` with the value as a `T`, or returns `None` when it is another type.
    /// While the value cannot change, `show` gets a copy that is dropped.
    pub fn with<T: Reflect + Clone, R>(&mut self, show: impl FnOnce(&mut T) -> R) -> Option<R> {
        match self {
            Self::Shown(value) => {
                let mut copy = value.downcast_ref::<T>()?.clone();
                Some(show(&mut copy))
            }
            Self::Edited(value) => value.downcast_mut::<T>().map(show),
        }
    }

    /// The `field` of a struct.
    pub fn field<'s>(&'s mut self, field: &'s NamedField) -> Option<Slot<'s>> {
        match self {
            Self::Shown(value) => field.get_reflect(*value).map(Slot::Shown),
            Self::Edited(value) => field.get_reflect_mut(&mut **value).map(Slot::Edited),
        }
    }

    /// The element of a list at `index`.
    pub fn element(&mut self, index: usize) -> Option<Slot<'_>> {
        match self {
            Self::Shown(value) => value.as_list()?.element(index).map(Slot::Shown),
            Self::Edited(value) => value.as_list_mut()?.element_mut(index).map(Slot::Edited),
        }
    }
}
