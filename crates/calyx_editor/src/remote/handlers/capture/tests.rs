use super::*;

#[test]
fn a_game_capture_renders_only_while_the_game_panel_has_no_size() {
    assert_eq!(
        game_capture_size(None, (800, 600), (1200, 700), (1920, 1080), 8192).unwrap(),
        None
    );
    assert_eq!(
        game_capture_size(None, (0, 0), (1200, 700), (1920, 1080), 8192).unwrap(),
        Some((1200, 700))
    );
    assert_eq!(
        game_capture_size(None, (0, 0), (0, 0), (1920, 1080), 8192).unwrap(),
        Some((1920, 1080))
    );
}

#[test]
fn a_requested_capture_size_wins_over_every_panel_size() {
    for game_panel in [(800, 600), (0, 0)] {
        assert_eq!(
            game_capture_size(Some((1920, 1080)), game_panel, (0, 0), (0, 0), 8192).unwrap(),
            Some((1920, 1080))
        );
    }
    assert_eq!(
        game_capture_size(Some((8192, 2)), (0, 0), (0, 0), (0, 0), 8192).unwrap(),
        Some((8192, 2))
    );
}

#[test]
fn a_requested_capture_size_out_of_range_is_a_bad_request() {
    for requested in [
        (0, 1080),
        (1920, 0),
        (1, 1080),
        (8193, 1080),
        (1920, 100_000),
    ] {
        let (kind, message) =
            game_capture_size(Some(requested), (800, 600), (0, 0), (0, 0), 8192).unwrap_err();
        assert_eq!(kind, ErrorKind::BadRequest);
        assert!(message.contains("2 to 8192 pixels"), "{message}");
    }
}

#[test]
fn a_game_capture_with_nothing_to_size_it_names_focus_game() {
    let (kind, message) = game_capture_size(None, (0, 0), (1, 1), (0, 0), 8192).unwrap_err();
    assert_eq!(kind, ErrorKind::BadRequest);
    assert!(message.contains("focus-game"), "{message}");
}
