use super::{SettledSize, SETTLE_TIME};
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_millis(16);

#[test]
fn the_first_size_counts_at_once() {
    let mut size = SettledSize::default();
    let start = Instant::now();
    assert_eq!(size.update((0, 0), start), (0, 0), "no size known yet");
    assert_eq!(size.update((1280, 720), start + FRAME), (1280, 720));
}

#[test]
fn a_drag_keeps_the_size_until_the_window_stays_at_a_new_one() {
    let mut size = SettledSize::default();
    let mut now = Instant::now();
    size.update((1280, 720), now);
    // Longer than the settle time, and through the first size again.
    for width in 1261..=1300 {
        now += FRAME;
        assert_eq!(size.update((width, 720), now), (1280, 720));
    }
    let almost = now + SETTLE_TIME - Duration::from_millis(1);
    assert_eq!(size.update((1300, 720), almost), (1280, 720));
    assert_eq!(size.update((1300, 720), now + SETTLE_TIME), (1300, 720));
}

#[test]
fn a_minimized_window_keeps_its_size() {
    let mut size = SettledSize::default();
    let start = Instant::now();
    size.update((1280, 720), start);
    assert_eq!(size.update((0, 0), start + SETTLE_TIME), (1280, 720));
    assert_eq!(
        size.update((1280, 720), start + SETTLE_TIME * 2),
        (1280, 720)
    );
}
