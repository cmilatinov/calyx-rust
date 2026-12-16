use super::SwapArc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[test]
fn load_returns_the_value_last_swapped_in() {
    let slot = SwapArc::new(Arc::new(1));
    assert_eq!(*slot.load(), 1);
    let previous = slot.swap(Arc::new(2));
    assert_eq!(*previous, 1);
    assert_eq!(*slot.load(), 2);
}

#[test]
fn a_loaded_value_outlives_the_swap_that_replaces_it() {
    let slot = SwapArc::new(Arc::new(String::from("first")));
    let held = slot.load();
    let previous = slot.swap(Arc::new(String::from("second")));
    // The slot's reference moved to `previous`; `held` keeps its own.
    assert_eq!(Arc::strong_count(&previous), 2);
    drop(previous);
    assert_eq!(*held, "first");
    assert_eq!(Arc::strong_count(&held), 1);
}

#[test]
fn dropping_the_slot_releases_its_value() {
    let value = Arc::new(5);
    let slot = SwapArc::new(value.clone());
    assert_eq!(Arc::strong_count(&value), 2);
    drop(slot);
    assert_eq!(Arc::strong_count(&value), 1);
}

#[test]
fn concurrent_loads_always_see_a_whole_published_value() {
    let slot = Arc::new(SwapArc::new(Arc::new(vec![0u64; 64])));
    let stop = Arc::new(AtomicBool::new(false));
    let readers: Vec<_> = (0..4)
        .map(|_| {
            let slot = slot.clone();
            let stop = stop.clone();
            std::thread::spawn(move || {
                let mut loads = 0u64;
                while !stop.load(Ordering::Relaxed) {
                    let value = slot.load();
                    assert!(value.iter().all(|n| *n == value[0]));
                    loads += 1;
                }
                loads
            })
        })
        .collect();
    for n in 1..=200u64 {
        let previous = slot.swap(Arc::new(vec![n; 64]));
        assert_eq!(previous[0], n - 1);
    }
    stop.store(true, Ordering::Relaxed);
    for reader in readers {
        reader.join().unwrap();
    }
    assert_eq!(slot.load()[0], 200);
}
