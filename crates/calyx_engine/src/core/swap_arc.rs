use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// An `Arc<T>` slot that readers load without a lock and a writer replaces
/// atomically.
///
/// A reader takes its own reference to the value current when it loads, and
/// keeps it however long it holds the `Arc`, across any later swap. A swap
/// publishes the new value to every load that starts after it.
///
/// It keeps no state outside itself: a project assembly links its own copy
/// of the engine, and with it its own copy of every `static` (see
/// `docs/design/project/project-assembly.md`), so a slot the editor's code
/// writes and the assembly's code reads must not rely on any. This is why
/// it is not `arc-swap`, whose readers register in global lists.
pub struct SwapArc<T> {
    /// The current value, as [`Arc::into_raw`] gives it; the slot owns one
    /// strong reference to it.
    current: AtomicPtr<T>,
    /// Loads that have read `current` and may not yet hold their own
    /// reference to what they read.
    loading: AtomicUsize,
    /// Serializes swaps.
    swapping: Mutex<()>,
}

impl<T> SwapArc<T> {
    /// Creates a slot holding `value`.
    pub fn new(value: Arc<T>) -> Self {
        Self {
            current: AtomicPtr::new(Arc::into_raw(value).cast_mut()),
            loading: AtomicUsize::new(0),
            swapping: Mutex::new(()),
        }
    }

    /// Returns the current value.
    pub fn load(&self) -> Arc<T> {
        self.loading.fetch_add(1, Ordering::SeqCst);
        let current = self.current.load(Ordering::SeqCst);
        // SAFETY: `current` came from `Arc::into_raw` and the slot holds a
        // strong reference to it. A swap that replaces it releases that
        // reference only once `loading` has been zero after the swap, and
        // this load keeps `loading` above zero until it holds its own.
        let value = unsafe {
            Arc::increment_strong_count(current);
            Arc::from_raw(current)
        };
        self.loading.fetch_sub(1, Ordering::SeqCst);
        value
    }

    /// Publishes `value` and returns the value it replaces, once no load
    /// that read the replaced value lacks its own reference to it.
    pub fn swap(&self, value: Arc<T>) -> Arc<T> {
        let _swapping = self
            .swapping
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let previous = self
            .current
            .swap(Arc::into_raw(value).cast_mut(), Ordering::SeqCst);
        // A load that starts after the swap reads the new value, so once
        // `loading` is zero every load of `previous` holds its reference.
        while self.loading.load(Ordering::SeqCst) != 0 {
            std::thread::yield_now();
        }
        // SAFETY: `previous` came from `Arc::into_raw`, and the slot's
        // strong reference to it passes to the returned `Arc`.
        unsafe { Arc::from_raw(previous) }
    }
}

impl<T> Drop for SwapArc<T> {
    fn drop(&mut self) {
        // SAFETY: the slot owns one strong reference to its current value.
        drop(unsafe { Arc::from_raw(*self.current.get_mut()) });
    }
}

// SAFETY: the slot hands out `Arc<T>`s across threads, as `Arc<T>` itself
// may be sent and shared when `T` is `Send + Sync`.
unsafe impl<T: Send + Sync> Send for SwapArc<T> {}
// SAFETY: as for `Send`.
unsafe impl<T: Send + Sync> Sync for SwapArc<T> {}

#[cfg(test)]
mod tests;
