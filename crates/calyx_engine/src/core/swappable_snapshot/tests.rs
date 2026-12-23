use super::SwappableSnapshot;

#[test]
fn load_returns_the_current_value() {
    let slot = SwappableSnapshot::new(1);
    assert_eq!(*slot.load(), 1);
}

#[test]
fn replace_publishes_to_every_clone_and_returns_the_old_value() {
    let slot = SwappableSnapshot::new(String::from("first"));
    let clone = slot.clone();
    let previous = slot.replace(String::from("second"));
    assert_eq!(*previous, "first");
    assert_eq!(*clone.load(), "second");
}

#[test]
fn a_loaded_snapshot_outlives_the_replace() {
    let slot = SwappableSnapshot::new(vec![1, 2, 3]);
    let snapshot = slot.load();
    slot.replace(Vec::new());
    assert_eq!(*snapshot, [1, 2, 3]);
    assert!(slot.load().is_empty());
}

#[test]
fn a_reader_holding_a_snapshot_loads_again_while_a_replace_runs() {
    let slot = SwappableSnapshot::new(0u64);
    let held = slot.load();
    let writer = {
        let slot = slot.clone();
        std::thread::spawn(move || {
            for value in 1..=100 {
                slot.replace(value);
            }
        })
    };
    for _ in 0..100 {
        let _ = slot.load();
    }
    writer.join().unwrap();
    assert_eq!(*held, 0);
    assert_eq!(*slot.load(), 100);
}
