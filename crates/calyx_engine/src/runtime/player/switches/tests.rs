use super::*;

#[test]
fn the_game_renders_at_a_share_of_the_window_and_never_at_no_pixels() {
    let size = |scale_percent, window| {
        let switches = RenderSwitches {
            scale_percent,
            ..Default::default()
        };
        switches.render_size(window)
    };
    assert_eq!(size(100, (1921, 1081)), (1921, 1081));
    assert_eq!(size(75, (1920, 1080)), (1440, 810));
    assert_eq!(size(50, (1920, 1080)), (960, 540));
    assert_eq!(size(50, (1921, 1)), (961, 1));
    assert_eq!(size(50, (0, 0)), (0, 0), "a minimized window");
}
