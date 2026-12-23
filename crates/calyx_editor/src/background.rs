use std::collections::HashMap;
use std::time::Duration;

use calyx_engine::core::{Shared, WeakShared};
use rusty_pool::{JoinHandle, ThreadPool};

/// The editor's background task executor: assembly builds, recovery
/// autosaves, material creation and packaging run on its thread pool.
pub struct Background {
    thread_pool: ThreadPool,
    task_list: HashMap<isize, usize>,
    background: WeakShared<Background>,
}

impl Background {
    /// Creates the background executor.
    pub fn new() -> Shared<Self> {
        Shared::new_cyclic(|background| Self {
            thread_pool: ThreadPool::new(1, 10, Duration::from_secs(30)),
            task_list: Default::default(),
            background,
        })
    }

    /// Returns the number of queued or running tasks for each task kind.
    pub fn task_list(&self) -> &HashMap<isize, usize> {
        &self.task_list
    }

    /// Whether a task of the kind `id` is queued or running.
    pub fn is_running(&self, id: impl Into<isize>) -> bool {
        self.task_list.contains_key(&id.into())
    }

    /// Returns the total number of queued or running tasks across all kinds.
    pub fn task_count(&self) -> usize {
        self.task_list.values().sum()
    }

    /// Schedules `task` on the background pool and tracks it under the kind
    /// `id` until the task completes or panics.
    pub fn execute<F: FnOnce() + Send + 'static>(
        &mut self,
        id: impl Into<isize>,
        task: F,
    ) -> JoinHandle<()> {
        let id = id.into();
        *self.task_list.entry(id).or_insert(0) += 1;
        let guard = TaskGuard {
            id,
            background: WeakShared::new(&self.background.upgrade().unwrap()),
        };
        self.thread_pool.evaluate(move || {
            let _guard = guard;
            task();
        })
    }
}

/// Releases a task's slot in the task list when dropped, including on panic.
struct TaskGuard {
    id: isize,
    background: WeakShared<Background>,
}

impl Drop for TaskGuard {
    fn drop(&mut self) {
        let Some(background) = self.background.upgrade() else {
            return;
        };
        let mut background = background.write();
        if let Some(count) = background.task_list.get_mut(&self.id) {
            *count -= 1;
            if *count == 0 {
                background.task_list.remove(&self.id);
            }
        }
    }
}

#[cfg(test)]
mod tests;
