use std::fmt;

use serde::de::Visitor;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

use crate as calyx_engine;
use crate::{
    reflect::{Reflect, ReflectDefault},
    scene::Scene,
    utils::TypeUuid,
};

use super::GameObject;

pub use self::remap::{deserialize_remapped, IdRemap};

mod remap;

/// Serializable reference to a [`GameObject`] by UUID.
///
/// This is the stable handle that components should store when they need to
/// point at another game object across serialization, prefab instantiation, or
/// scene reloads.
#[derive(Default, Clone, Copy, TypeUuid, Reflect)]
#[uuid = "a20d9c21-adea-4af1-ad75-05828aad89de"]
#[reflect(Default)]
pub struct GameObjectRef {
    id: Uuid,
}

impl Serialize for GameObjectRef {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        self.id.serialize(serializer)
    }
}

/// Deserializes as a newtype struct around the uuid, so the deserializer
/// [`deserialize_remapped`] wraps around component data can remap it. Every
/// other deserializer reads the uuid as it is.
impl<'de> Deserialize<'de> for GameObjectRef {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct IdVisitor;

        impl<'de> Visitor<'de> for IdVisitor {
            type Value = GameObjectRef;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a game object uuid")
            }

            fn visit_newtype_struct<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
            where
                D: Deserializer<'de>,
            {
                Uuid::deserialize(deserializer).map(GameObjectRef::new)
            }
        }

        deserializer.deserialize_newtype_struct(remap::NEWTYPE_NAME, IdVisitor)
    }
}

impl GameObjectRef {
    /// Creates a reference from a game object's persistent UUID.
    pub fn new(id: Uuid) -> Self {
        Self { id }
    }
}

impl GameObjectRef {
    /// Resolves the referenced game object inside `scene`.
    pub fn game_object(&self, scene: &Scene) -> Option<GameObject> {
        scene.find(self.id)
    }

    /// Returns the persistent UUID stored by this reference.
    pub fn id(&self) -> Uuid {
        self.id
    }
}
