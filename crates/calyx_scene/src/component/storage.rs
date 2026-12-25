//! The hidden storage trait `#[component]` implements.

use legion::storage::ComponentTypeId;
use legion::world::{Entry, EntryMut, EntryRef, SubWorld};
use legion::World;

use crate::component::Component;
use crate::reflect::Reflect;
use crate::scene::IdRemap;

/// Type-erased access to a concrete component stored in a Legion entity.
///
/// `#[component]` implements it, and nothing else should: it is the ECS and
/// serialization plumbing behind [`Component`], reachable only through the
/// hidden `calyx_engine::__private` module the generated code names.
///
/// Its methods operate on the concrete component stored in the
/// `Scene` ECS world. The component registry keeps prototype instances that use
/// these methods to find, serialize, deserialize, and bind real component values
/// without knowing their Rust type at the call site.
pub trait ComponentStorage: Reflect {
    /// Returns the Legion `ComponentTypeId` for the concrete component type.
    fn component_type_id(&self) -> ComponentTypeId;

    /// Returns a shared reference to this component type on the given entity,
    /// or `None` if the entity does not have it.
    fn get_instance<'a>(&self, entry: &'a EntryRef) -> Option<&'a dyn Component>;

    /// Returns an exclusive reference to this component type on the given entity,
    /// or `None` if the entity does not have it.
    fn get_instance_mut<'a>(&self, entry: &'a mut Entry) -> Option<&'a mut dyn Component>;

    /// Add a new component instance, carried as `Box<dyn Reflect>`, to the entity.
    /// Returns `true` if the downcast to the concrete type succeeded.
    fn bind_instance(&self, entry: &mut Entry, instance: Box<dyn Reflect>) -> bool;

    /// Splits `world` in two: the first half allows access only to this
    /// component type, the second to every other type. Both halves borrow
    /// `world` mutably, so nothing else reaches it while they live.
    fn split_world<'w>(&self, world: &'w mut World) -> (SubWorld<'w>, SubWorld<'w>);

    /// Returns an exclusive reference to this component type through an
    /// entry of a world split by [`Self::split_world`], or `None` if the
    /// entity does not have it or the entry's world cannot write it.
    fn split_instance_mut<'a>(&self, entry: EntryMut<'a>) -> Option<&'a mut dyn Component>;

    /// Remove this component type from the entity.
    fn remove_instance(&self, entry: &mut Entry);

    /// Serialize this component's current state to JSON.
    fn serialize(&self) -> Option<serde_json::Value>;

    /// Deserialize a component from JSON, returning an owned `Box<dyn Reflect>`.
    ///
    /// # Errors
    ///
    /// Returns the serde error when `value` does not match the component's
    /// serialized shape.
    fn deserialize(&self, value: &serde_json::Value)
        -> Result<Box<dyn Reflect>, serde_json::Error>;

    /// Deserializes a component like [`Self::deserialize`], with every
    /// [`GameObjectRef`](crate::scene::GameObjectRef) in it remapped through
    /// `remap`, from old object ids to new ones.
    ///
    /// `#[component]` implements it with
    /// [`deserialize_remapped`](crate::scene::deserialize_remapped), which
    /// carries `remap` in the deserializer itself.
    ///
    /// # Errors
    ///
    /// Returns the serde error when `value` does not match the component's
    /// serialized shape.
    fn deserialize_remapped(
        &self,
        value: &serde_json::Value,
        remap: &IdRemap,
    ) -> Result<Box<dyn Reflect>, serde_json::Error>;

    /// Convenience: deserialize JSON and assign the result to `self` in place.
    fn deserialize_in_place(&mut self, value: &serde_json::Value) -> bool {
        match self.deserialize(value) {
            Ok(value) => self.assign(value),
            Err(err) => {
                log::warn!(
                    "Failed to deserialize component {}: {err}",
                    self.type_name()
                );
                false
            }
        }
    }
}
