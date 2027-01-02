use std::time::{Duration, Instant};

/// How long the window keeps one size before the game renders at it.
const SETTLE_TIME: Duration = Duration::from_millis(150);

/// The last size at which the window stayed for [`SETTLE_TIME`]. Dragging the
/// window's edge changes its size on every frame, and making new render
/// targets for each size is slow, most of all on a GPU whose memory is nearly
/// full.
#[derive(Debug, Default)]
pub(super) struct SettledSize {
    settled: (u32, u32),
    /// The window's size in the last frame, and since when it has had it.
    window: Option<((u32, u32), Instant)>,
}

impl SettledSize {
    /// The settled size in a frame at `now`, in which the window has the size
    /// `window`. The first size counts at once. A minimized window, with a
    /// side of zero, changes nothing.
    pub fn update(&mut self, window: (u32, u32), now: Instant) -> (u32, u32) {
        if window.0 == 0 || window.1 == 0 {
            return self.settled;
        }
        let since = match self.window {
            Some((size, since)) if size == window => since,
            Some(_) => now,
            None => {
                self.settled = window;
                now
            }
        };
        self.window = Some((window, since));
        if now.duration_since(since) >= SETTLE_TIME {
            self.settled = window;
        }
        self.settled
    }
}

#[cfg(test)]
mod tests;
