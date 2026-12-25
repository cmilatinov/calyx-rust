use crate::core::Resource;
use crate::reflect::TypeName;
use crate::utils::TypeUuid;
use sha1::Digest;
use std::fmt::{Debug, Formatter};
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard, Weak};
use uuid::Uuid;

const SHARED_WRAPPER_UUID: [u8; 16] = [
    0x0C, 0xFC, 0xB5, 0xED, 0xA9, 0xF5, 0x41, 0xEC, 0x87, 0x4B, 0x24, 0xCD, 0x3F, 0x01, 0xB1, 0x2A,
];
const READ_ONLY_SHARED_WRAPPER_UUID: [u8; 16] = [
    0x17, 0xEF, 0x5A, 0xE1, 0x2C, 0xD0, 0x42, 0x9F, 0x84, 0x52, 0xA0, 0x21, 0x65, 0x55, 0xB0, 0x6A,
];

/// Derives a stable UUID for a generic wrapper type from its own UUID and the wrapped type's.
pub(crate) fn wrapper_type_uuid(wrapper_uuid: &[u8; 16], inner_uuid: Uuid) -> Uuid {
    let mut hasher = sha1::Sha1::new();
    hasher.update(wrapper_uuid);
    hasher.update(inner_uuid.as_bytes());
    let hash = hasher.finalize();
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&hash.as_slice()[0..16]);
    Uuid::from_bytes(bytes)
}

/// Reference-counted, lock-protected shared handle used throughout the
/// engine. It carries no identifier; an asset handle with its asset id is
/// `AssetHandle`.
pub struct Shared<T: ?Sized> {
    /// For the engine's asset handles, which cast it to erase an asset's type.
    #[doc(hidden)]
    pub inner: Arc<RwLock<T>>,
}

impl<T> Shared<T> {
    /// Creates a new shared handle around `value`.
    pub fn new(value: T) -> Self {
        Self {
            inner: Arc::new(RwLock::new(value)),
        }
    }

    /// Creates a cyclic shared handle, passing a weak handle into the
    /// constructor.
    pub fn new_cyclic<F: FnOnce(WeakShared<T>) -> T>(data_fn: F) -> Self {
        Self {
            inner: Arc::new_cyclic(|weak| {
                RwLock::new(data_fn(WeakShared {
                    inner: weak.clone(),
                }))
            }),
        }
    }

    /// Rebuilds a [`Shared`] from a raw `RwLock` pointer.
    ///
    /// # Safety
    ///
    /// `ptr` must have been produced by [`Arc::into_raw`] for the same `T`.
    pub unsafe fn from_raw(ptr: *const RwLock<T>) -> Self {
        Self {
            inner: Arc::from_raw(ptr),
        }
    }
}

impl<T: ?Sized> Shared<T> {
    /// Returns a non-owning weak handle to the same value.
    pub fn downgrade(&self) -> WeakShared<T> {
        WeakShared::new(self)
    }

    /// Acquires a read lock.
    pub fn read(&self) -> RwLockReadGuard<'_, T> {
        self.inner.read().unwrap()
    }

    /// Acquires a write lock.
    pub fn write(&self) -> RwLockWriteGuard<'_, T> {
        self.inner.write().unwrap()
    }

    /// Converts this shared handle into a read-only wrapper.
    pub fn readonly(&self) -> ReadOnlyShared<T> {
        ReadOnlyShared::from_shared(self.clone())
    }

    /// Returns the address identity of the shared allocation.
    pub fn ptr_id(&self) -> usize {
        &*self.inner as *const _ as *const () as usize
    }
}

impl<T: ?Sized> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T: Debug> Debug for Shared<T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "Shared({:?})", self.read())
    }
}

impl<T: TypeName> TypeName for Shared<T> {
    fn type_name() -> &'static str {
        std::any::type_name::<Shared<T>>()
    }

    fn type_name_short() -> &'static str {
        T::type_name_short()
    }
}

impl<T: TypeUuid> TypeUuid for Shared<T> {
    fn type_uuid() -> Uuid {
        wrapper_type_uuid(&SHARED_WRAPPER_UUID, T::type_uuid())
    }
}

impl<T: Resource> Resource for Shared<T> {}

/// Read-only wrapper around a [`Shared`] that exposes only shared access.
pub struct ReadOnlyShared<T: ?Sized> {
    inner: Shared<T>,
}

impl<T: ?Sized> ReadOnlyShared<T> {
    /// Wraps an existing [`Shared`] as read-only.
    pub fn from_shared(inner: Shared<T>) -> Self {
        Self { inner }
    }

    /// Acquires a read lock.
    pub fn read(&self) -> RwLockReadGuard<'_, T> {
        self.inner.read()
    }

    /// Returns the address identity of the shared allocation.
    pub fn ptr_id(&self) -> usize {
        self.inner.ptr_id()
    }
}

impl<T: ?Sized + Debug> Debug for ReadOnlyShared<T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "ReadOnlyShared({:?})", self.read())
    }
}

impl<T: ?Sized + TypeName> TypeName for ReadOnlyShared<T> {
    fn type_name() -> &'static str {
        std::any::type_name::<ReadOnlyShared<T>>()
    }

    fn type_name_short() -> &'static str {
        T::type_name_short()
    }
}

impl<T: ?Sized> Clone for ReadOnlyShared<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T: TypeUuid> TypeUuid for ReadOnlyShared<T> {
    fn type_uuid() -> Uuid {
        wrapper_type_uuid(&READ_ONLY_SHARED_WRAPPER_UUID, T::type_uuid())
    }
}

impl<T: Resource> Resource for ReadOnlyShared<T> {}

/// Non-owning weak handle produced from a [`Shared`].
pub struct WeakShared<T: ?Sized> {
    inner: Weak<RwLock<T>>,
}

impl<T: ?Sized> WeakShared<T> {
    /// Creates a weak handle from `shared`.
    pub fn new(shared: &Shared<T>) -> Self {
        Self {
            inner: Arc::downgrade(&shared.inner),
        }
    }

    /// Attempts to upgrade this weak handle into a strong [`Shared`].
    pub fn upgrade(&self) -> Option<Shared<T>> {
        self.inner.upgrade().map(|inner| Shared { inner })
    }
}

#[cfg(test)]
mod tests;
