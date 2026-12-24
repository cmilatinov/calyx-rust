use super::{composite_hud, requested_capture_size};
use calyx_remote_protocol::{CaptureTarget, ErrorKind};
use image::{Rgba, RgbaImage};

#[test]
fn the_hud_covers_the_game_view_by_its_alpha() {
    let mut view = RgbaImage::from_pixel(3, 1, Rgba([200, 100, 50, 255]));
    let mut hud = RgbaImage::new(3, 1);
    // Clear, opaque white, and half-covering premultiplied black.
    hud.put_pixel(1, 0, Rgba([255, 255, 255, 255]));
    hud.put_pixel(2, 0, Rgba([0, 0, 0, 128]));
    composite_hud(&mut view, &hud).unwrap();
    assert_eq!(view.get_pixel(0, 0), &Rgba([200, 100, 50, 255]));
    assert_eq!(view.get_pixel(1, 0), &Rgba([255, 255, 255, 255]));
    assert_eq!(view.get_pixel(2, 0), &Rgba([100, 50, 25, 255]));
}

#[test]
fn a_hud_of_another_size_is_refused() {
    let mut view = RgbaImage::new(4, 4);
    assert!(composite_hud(&mut view, &RgbaImage::new(2, 2)).is_err());
}

#[test]
fn a_capture_size_is_refused_past_the_limits_and_off_the_game() {
    let request = |size, limit| requested_capture_size(CaptureTarget::Game, Some(size), limit);
    assert_eq!(request([1920, 1080], 16384), Ok(Some((1920, 1080))));
    assert_eq!(request([8192, 2], 16384), Ok(Some((8192, 2))));
    for size in [
        [0, 1080],
        [1920, 0],
        [1, 1080],
        [8193, 1080],
        [1920, 100_000],
    ] {
        let (kind, message) = request(size, 16384).unwrap_err();
        assert_eq!(kind, ErrorKind::BadRequest);
        assert!(message.contains("2 to 8192 pixels"), "{message}");
    }
    let (_, message) = request([1920, 4096], 2048).unwrap_err();
    assert!(message.contains("2 to 2048 pixels"), "{message}");

    for target in [CaptureTarget::Window, CaptureTarget::Viewport] {
        assert_eq!(requested_capture_size(target, None, 16384), Ok(None));
        let (kind, message) =
            requested_capture_size(target, Some([1920, 1080]), 16384).unwrap_err();
        assert_eq!(kind, ErrorKind::BadRequest);
        assert!(message.contains("--target game"), "{message}");
    }
}
