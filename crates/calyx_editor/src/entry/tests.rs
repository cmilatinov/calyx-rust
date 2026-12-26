use super::*;

#[test]
fn the_window_waits_for_vertical_sync_unless_it_is_turned_off() {
    let present_mode = |vsync_off| window_configuration(vsync_off).present_mode;
    assert_eq!(present_mode(false), wgpu_configuration().present_mode);
    assert_eq!(present_mode(true), wgpu::PresentMode::AutoNoVsync);
}
