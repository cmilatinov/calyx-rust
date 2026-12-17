use egui_wgpu::wgpu;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// A wgpu validation error scope on a device, so an error is returned
/// rather than reaching the device's default handler, which panics. The
/// scope is popped when the guard is dropped, so an early return or a panic
/// between push and pop never leaves it on the device's stack.
///
/// wgpu keeps one error-scope stack per device, shared by every thread, so a
/// scope also holds [`SCOPE_LOCK`] from push to pop. Without it, scopes opened
/// on two threads at once could pop each other's errors. Scopes do not nest.
pub(super) struct ValidationScope<'a> {
    device: Option<&'a wgpu::Device>,
    // Released after `drop` pops the scope.
    _lock: MutexGuard<'static, ()>,
}

static SCOPE_LOCK: Mutex<()> = Mutex::new(());

impl<'a> ValidationScope<'a> {
    pub(super) fn push(device: &'a wgpu::Device) -> Self {
        let lock = SCOPE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        device.push_error_scope(wgpu::ErrorFilter::Validation);
        Self {
            device: Some(device),
            _lock: lock,
        }
    }

    /// Pops the scope, returning the first validation error raised in it.
    pub(super) fn pop(mut self) -> Option<wgpu::Error> {
        Self::pop_from(self.device.take()?)
    }

    fn pop_from(device: &wgpu::Device) -> Option<wgpu::Error> {
        pollster::block_on(device.pop_error_scope())
    }
}

impl Drop for ValidationScope<'_> {
    /// Pops a scope that was not popped explicitly, logging its error.
    fn drop(&mut self) {
        if let Some(error) = self.device.take().and_then(Self::pop_from) {
            log::error!("wgpu validation error in an abandoned error scope: {error}");
        }
    }
}

#[cfg(test)]
mod tests;
