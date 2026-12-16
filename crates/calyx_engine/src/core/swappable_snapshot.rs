use std::sync::{Arc, RwLock};

/// A shared value that readers take as a snapshot and a writer replaces whole.
///
/// [`Self::load`] returns the current value as an `Arc`, which the reader keeps
/// for as long as it needs, holding no lock. [`Self::replace`] makes a new value
/// current for every later load and returns the old one. A reader that loaded
/// the old value keeps it until it drops its `Arc`.
///
/// Cloning is cheap, and every clone shares the same current value. The lock
/// inside is held only to clone or swap the `Arc`, so a thread that loads
/// again while it holds a snapshot never waits on itself.
pub struct SwappableSnapshot<T> {
    current: Arc<RwLock<Arc<T>>>,
}

impl<T> SwappableSnapshot<T> {
    /// Creates a snapshot slot holding `value`.
    pub fn new(value: T) -> Self {
        Self {
            current: Arc::new(RwLock::new(Arc::new(value))),
        }
    }

    /// The current value.
    pub fn load(&self) -> Arc<T> {
        self.current
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Makes `value` the current value and returns the one it replaces.
    pub fn replace(&self, value: T) -> Arc<T> {
        let mut current = self
            .current
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        std::mem::replace(&mut *current, Arc::new(value))
    }
}

impl<T> Clone for SwappableSnapshot<T> {
    fn clone(&self) -> Self {
        Self {
            current: self.current.clone(),
        }
    }
}

#[cfg(test)]
mod tests;
