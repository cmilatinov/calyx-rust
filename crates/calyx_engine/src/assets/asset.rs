#![allow(missing_docs)]

use std::any::{Any, TypeId};
use std::ops::Deref;
use std::path::Path;
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

use serde::de::DeserializeSeed;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

use calyx_engine_derive::reflect_trait;
use calyx_engine_derive::{impl_extern_type_uuid, impl_reflect_value};

use crate as calyx_engine;
use crate::assets::animation_graph::AnimationGraph;
use crate::assets::error::AssetError;
use crate::assets::material::Material;
use crate::assets::mesh::Mesh;
use crate::assets::post_process_profile::PostProcessProfile;
use crate::assets::texture::Texture;
use crate::assets::{BackgroundLoad, LoadedAsset};
use crate::context::{ReadOnlyAssetContext, ReadOnlyRegistryContext};
use crate::core::{ReadOnlyShared, Shared, WeakShared};
use crate::render::Shader;
use crate::scene::Prefab;
use crate::utils::{ContextSeed, TypeUuid};

use super::animation::Animation;
use super::skybox::Skybox;

/// Stable UUID used to identify an asset instance.
pub type AssetId = Uuid;

/// Trait implemented by loadable asset types.
pub trait Asset: Any + Send + Sync {
    /// Returns the display name for this asset type.
    fn asset_name() -> &'static str
    where
        Self: Sized,
    {
        std::any::type_name::<Self>()
    }
    /// Returns the file extensions handled by this asset type.
    fn file_extensions() -> &'static [&'static str]
    where
        Self: Sized,
    {
        &[]
    }
    /// Loads an asset value from `path`.
    fn from_file(
        assets: &ReadOnlyAssetContext,
        path: &Path,
    ) -> Result<LoadedAsset<Self>, AssetError>
    where
        Self: Sized;
    /// Decides whether a hot reload may replace `previous`, the live value,
    /// with `self`, freshly loaded from the changed source. An error refuses
    /// the reload: the registry keeps `previous` and records the error. It
    /// may also carry state over from `previous`. Accepts every reload by
    /// default.
    fn accept_reload(&mut self, _previous: &Self) -> Result<(), AssetError>
    where
        Self: Sized,
    {
        Ok(())
    }
    /// Writes the asset back to disk when supported.
    fn to_file(&self, _path: &Path) -> Result<(), std::io::Error> {
        Ok(())
    }
}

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

/// Serializable reference to an asset of type `T`.
pub struct AssetRef<T: Asset + TypeUuid> {
    id: Uuid,
    inner: Option<AssetHandle<T>>,
}

impl<T: Asset + TypeUuid> From<Option<AssetHandle<T>>> for AssetRef<T> {
    fn from(value: Option<AssetHandle<T>>) -> Self {
        Self {
            id: value.clone().map(|r| r.id()).unwrap_or_default(),
            inner: value,
        }
    }
}

impl<T: Asset + TypeUuid> Default for AssetRef<T> {
    fn default() -> Self {
        Self {
            id: Uuid::nil(),
            inner: None,
        }
    }
}

impl<T: Asset + TypeUuid> Clone for AssetRef<T> {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            inner: None,
        }
    }
}

/// Two references are equal when they name the same asset.
impl<T: Asset + TypeUuid> PartialEq for AssetRef<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<T: Asset + TypeUuid> std::fmt::Debug for AssetRef<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("AssetRef").field(&self.id).finish()
    }
}

impl<T: Asset + TypeUuid> Serialize for AssetRef<T> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        Uuid::serialize(&self.id, serializer)
    }
}

impl<'de, T: Asset + TypeUuid> Deserialize<'de> for AssetRef<T> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let id = Uuid::deserialize(deserializer)?;
        Ok(Self { id, inner: None })
    }
}

impl<T: Asset + TypeUuid> AssetRef<T> {
    /// Creates an unresolved asset reference from a known asset UUID.
    pub fn from_id(id: Uuid) -> AssetRef<T> {
        Self { id, inner: None }
    }

    /// Resolves this asset reference through `context`.
    pub fn get_ref(&self, context: &ReadOnlyRegistryContext) -> Option<AssetHandle<T>> {
        context.assets.read().load_by_id(self.id).ok()
    }

    /// Resolves this asset reference through `context` without waiting for
    /// the asset to load: an uncached asset loads on a background thread and
    /// reports [`BackgroundLoad::Loading`] until it is ready.
    pub fn get_ref_in_background(&self, context: &ReadOnlyRegistryContext) -> BackgroundLoad<T> {
        context.assets.read().load_by_id_in_background(self.id)
    }
}

#[allow(missing_docs)]
#[reflect_trait]
/// Object-safe access to typed asset references used by reflection and the
/// editor.
pub trait AssetAccess: Any + Send + Sync {
    /// Returns the referenced asset type UUID.
    fn asset_type_uuid(&self) -> Uuid;
    /// Clears any cached resolved asset handle.
    fn clear_cache(&mut self);
    /// Returns the referenced asset UUID.
    fn id(&self) -> Uuid;
    /// Returns the referenced asset UUID mutably.
    fn id_mut(&mut self) -> &mut Uuid;
    /// Resolves the reference as a type-erased asset handle.
    fn get_asset_ref(&mut self, context: &ReadOnlyAssetContext) -> Option<AssetHandle<dyn Asset>>;
    /// Replaces the referenced asset UUID and refreshes the cache.
    fn set_asset_ref(&mut self, context: &ReadOnlyAssetContext, asset_id: Option<Uuid>);
}

impl<T: Asset + TypeUuid> AssetAccess for AssetRef<T> {
    fn asset_type_uuid(&self) -> Uuid {
        T::type_uuid()
    }

    fn clear_cache(&mut self) {
        self.inner.take();
    }

    fn id(&self) -> Uuid {
        self.id
    }

    fn id_mut(&mut self) -> &mut Uuid {
        &mut self.id
    }

    fn get_asset_ref(&mut self, context: &ReadOnlyAssetContext) -> Option<AssetHandle<dyn Asset>> {
        let asset_ref = context.registries.assets.read().load_by_id(self.id).ok();
        self.inner = asset_ref.clone();
        asset_ref.map(|r| r.as_asset())
    }

    fn set_asset_ref(&mut self, context: &ReadOnlyAssetContext, asset_id: Option<Uuid>) {
        self.clear_cache();
        self.id = asset_id.unwrap_or_default();
        self.inner = context
            .registries
            .assets
            .read()
            .load_by_id::<T>(self.id)
            .ok();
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

impl_extern_type_uuid!(AssetRef<Mesh>, "082319aa-393d-4630-a9fb-470ed6d030b8");
impl_extern_type_uuid!(AssetRef<Shader>, "c8689617-519a-4e5e-8b47-50af43c4bb68");
impl_extern_type_uuid!(AssetRef<Texture>, "a3007cc8-f56c-4310-8a57-17d9d8580e56");
impl_extern_type_uuid!(AssetRef<Material>, "eae48303-d3b8-46d3-9647-adad3765a2a2");
impl_extern_type_uuid!(AssetRef<Skybox>, "7ed82d25-fa2a-4705-afa8-7865749b5839");
impl_extern_type_uuid!(AssetRef<Animation>, "8ea7e7bd-2481-4096-a682-9bf5793e0bfa");
impl_extern_type_uuid!(
    AssetRef<AnimationGraph>,
    "3c20b700-e0a1-4a01-bd53-246c1d1a292c"
);
impl_extern_type_uuid!(AssetRef<Prefab>, "6c255f88-b471-421f-8e61-c04a95a918f3");
impl_extern_type_uuid!(
    AssetRef<PostProcessProfile>,
    "79634ff0-07bb-4251-af4e-59dac4283a62"
);

impl_reflect_value!(AssetRef<Mesh>(AssetAccess));
impl_reflect_value!(AssetRef<Shader>(AssetAccess));
impl_reflect_value!(AssetRef<Texture>(AssetAccess));
impl_reflect_value!(AssetRef<Material>(AssetAccess));
impl_reflect_value!(AssetRef<Skybox>(AssetAccess));
impl_reflect_value!(AssetRef<Animation>(AssetAccess));
impl_reflect_value!(AssetRef<AnimationGraph>(AssetAccess));
impl_reflect_value!(AssetRef<Prefab>(AssetAccess));
impl_reflect_value!(AssetRef<PostProcessProfile>(AssetAccess));
