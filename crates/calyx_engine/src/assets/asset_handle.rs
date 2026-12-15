use std::any::TypeId;
use std::ops::Deref;
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

use serde::de::DeserializeSeed;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

use crate::assets::{Asset, AssetId};
use crate::context::ReadOnlyAssetContext;
use crate::core::{ReadOnlyShared, Shared, WeakShared};
use crate::utils::{ContextSeed, TypeUuid};

/// Shared, lock-protected handle to a loaded asset, carrying the asset's id.
///
/// The asset registry hands these out; an asset built in memory and never
/// registered has a nil id.
pub struct AssetHandle<T: ?Sized> {
    id: AssetId,
    shared: Shared<T>,
}

impl<T> AssetHandle<T> {
    /// Creates a handle to `value` with the asset id `id`.
    pub fn from_id_value(id: AssetId, value: T) -> Self {
        Self {
            id,
            shared: Shared::new(value),
        }
    }

    /// Creates a handle to `value` with a nil asset id.
    pub fn new(value: T) -> Self {
        Self::from_id_value(Uuid::nil(), value)
    }
}

impl<T: ?Sized> AssetHandle<T> {
    /// Acquires a read lock.
    pub fn read(&self) -> RwLockReadGuard<'_, T> {
        self.shared.read()
    }

    /// Acquires a write lock.
    pub fn write(&self) -> RwLockWriteGuard<'_, T> {
        self.shared.write()
    }

    /// Returns a non-owning weak handle to the same asset.
    pub fn downgrade(&self) -> WeakAssetHandle<T> {
        WeakAssetHandle {
            id: self.id,
            shared: self.shared.downgrade(),
        }
    }

    /// Converts this handle into a read-only wrapper.
    pub fn readonly(&self) -> ReadOnlyAssetHandle<T> {
        ReadOnlyAssetHandle {
            id: self.id,
            shared: self.shared.readonly(),
        }
    }

    /// Returns the asset id attached to this handle.
    pub fn id(&self) -> AssetId {
        self.id
    }

    /// Returns the address identity of the shared allocation.
    pub fn ptr_id(&self) -> usize {
        self.shared.ptr_id()
    }
}

impl<T: ?Sized> Clone for AssetHandle<T> {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            shared: self.shared.clone(),
        }
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for AssetHandle<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AssetHandle({:?})", self.read())
    }
}

impl<T: Asset + TypeUuid> AssetHandle<T> {
    /// Converts a typed asset handle into a type-erased asset handle.
    pub fn as_asset(&self) -> AssetHandle<dyn Asset> {
        let inner = unsafe {
            Arc::from_raw(Arc::into_raw(self.shared.inner.clone()) as *const RwLock<dyn Asset>)
        };
        AssetHandle {
            id: self.id,
            shared: Shared { inner },
        }
    }
}

/// Non-owning weak handle produced from an [`AssetHandle`].
pub struct WeakAssetHandle<T: ?Sized> {
    id: AssetId,
    shared: WeakShared<T>,
}

impl<T: ?Sized> WeakAssetHandle<T> {
    /// Attempts to upgrade this weak handle into a strong [`AssetHandle`].
    pub fn upgrade(&self) -> Option<AssetHandle<T>> {
        self.shared.upgrade().map(|shared| AssetHandle {
            id: self.id,
            shared,
        })
    }
}

/// Read-only wrapper around an [`AssetHandle`] that exposes only shared
/// access.
pub struct ReadOnlyAssetHandle<T: ?Sized> {
    id: AssetId,
    shared: ReadOnlyShared<T>,
}

impl<T: ?Sized> ReadOnlyAssetHandle<T> {
    /// Acquires a read lock.
    pub fn read(&self) -> RwLockReadGuard<'_, T> {
        self.shared.read()
    }

    /// Returns the asset id attached to the underlying handle.
    pub fn id(&self) -> AssetId {
        self.id
    }

    /// Returns the address identity of the shared allocation.
    pub fn ptr_id(&self) -> usize {
        self.shared.ptr_id()
    }
}

impl<T: ?Sized> Clone for ReadOnlyAssetHandle<T> {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            shared: self.shared.clone(),
        }
    }
}

impl<T: ?Sized + std::fmt::Debug> std::fmt::Debug for ReadOnlyAssetHandle<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ReadOnlyAssetHandle({:?})", self.read())
    }
}

impl AssetHandle<dyn Asset> {
    /// Attempts to downcast this type-erased asset reference to `A`.
    pub fn try_downcast<A: Asset>(&self) -> Option<AssetHandle<A>> {
        if self.read().deref().type_id() == TypeId::of::<A>() {
            let inner = unsafe {
                Arc::from_raw(Arc::into_raw(self.shared.inner.clone()) as *const RwLock<A>)
            };
            Some(AssetHandle {
                id: self.id,
                shared: Shared { inner },
            })
        } else {
            None
        }
    }
}

impl<T: Asset + TypeUuid> Serialize for AssetHandle<T> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        self.id().serialize(serializer)
    }
}

impl<'de, T: Asset + TypeUuid> DeserializeSeed<'de>
    for ContextSeed<'de, ReadOnlyAssetContext, AssetHandle<T>>
{
    type Value = AssetHandle<T>;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        let id = Uuid::deserialize(deserializer)?;
        self.context
            .registries
            .assets
            .read()
            .load_by_id::<T>(id)
            .map_err(|err| serde::de::Error::custom(format!("{err:?}")))
    }
}
