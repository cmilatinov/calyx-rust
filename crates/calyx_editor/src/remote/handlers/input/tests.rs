use super::*;
use crate::remote::runtime::tests::test_runtime;

#[test]
fn oversized_waits_are_rejected_instead_of_allocating() {
    let runtime = test_runtime();
    let events = [InputEventSpec::Wait { frames: u32::MAX }];
    let (kind, message) = compile_input_events(&events, &runtime)
        .expect_err("an unbounded wait must not allocate a bucket per frame");
    assert_eq!(kind, ErrorKind::BadRequest);
    assert!(message.contains("frames"), "unexpected message: {message}");
}

#[test]
fn oversized_key_holds_are_rejected() {
    let runtime = test_runtime();
    let events = [InputEventSpec::KeyPress {
        key: "W".to_string(),
        hold_frames: Some(u32::MAX),
    }];
    let (kind, _) = compile_input_events(&events, &runtime)
        .expect_err("an unbounded hold must not allocate a bucket per frame");
    assert_eq!(kind, ErrorKind::BadRequest);
}

#[test]
fn key_press_schedules_the_release_after_the_hold() {
    let runtime = test_runtime();
    let events = [InputEventSpec::KeyPress {
        key: "W".to_string(),
        hold_frames: Some(3),
    }];
    let buckets = compile_input_events(&events, &runtime).expect("script should compile");
    assert_eq!(buckets.len(), 4, "press at 0, release at 3");
    assert_eq!(buckets[0].len(), 1);
    assert_eq!(buckets[3].len(), 1);
    assert!(buckets[1].is_empty() && buckets[2].is_empty());
}

#[test]
fn a_trailing_wait_extends_the_schedule() {
    let runtime = test_runtime();
    let events = [
        InputEventSpec::KeyDown {
            key: "W".to_string(),
            modifiers: None,
        },
        InputEventSpec::Wait { frames: 4 },
    ];
    let buckets = compile_input_events(&events, &runtime).expect("script should compile");
    // The response must not land before the waited-out frames elapse.
    assert_eq!(buckets.len(), 4);
    assert_eq!(buckets[0].len(), 1);
}
