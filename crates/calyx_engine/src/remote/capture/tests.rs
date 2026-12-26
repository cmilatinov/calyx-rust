use super::{composite_hud, requested_capture_size, HudCapture};
use crate as calyx_engine;
use crate::component::{component, ComponentHud, ComponentReadContext, HookTarget};
use crate::scene::Scene;
use crate::test_support::{test_registries, test_render_context, SceneBuilder};
use crate::ui::*;
use calyx_remote_protocol::{CaptureTarget, ErrorKind};
use image::{Rgba, RgbaImage};
use std::time::Duration;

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

/// A white box that fades in and out over a second.
#[component(uuid = "2f6a9c14-5b3d-4e08-9d71-c4e8a03b57f6", hooks(Hud))]
#[derive(Default, Clone, Copy)]
struct TestHudFadingBox {
    hidden: bool,
}

impl ComponentHud for TestHudFadingBox {
    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        _ui: &UiContext,
        _viewport: UiRect,
    ) -> Option<Element> {
        let hidden = this.read(ctx.scene, |it| it.hidden)?;
        let fade = Motion::new(Transition::new(1.0, Easing::Linear)).opacity(0.0);
        (!hidden).then(|| {
            sized_box()
                .id("fading-box")
                .enter(fade)
                .leave(fade)
                .background(UiColor::WHITE)
                .width(UiLength::Px(64.0))
                .height(UiLength::Px(64.0))
        })
    }
}

fn scene() -> (Scene, crate::scene::GameObject) {
    let mut builder = SceneBuilder::new(test_registries());
    let object = builder.spawn("hud");
    builder.add_component(object, TestHudFadingBox::default());
    (builder.finish(), object)
}

#[test]
fn a_capture_shows_the_hud_with_its_animations_at_their_end() {
    let (mut scene, object) = scene();
    let context = test_render_context();
    let mut capture = HudCapture::default();
    let mut paint = |scene: &Scene| capture.paint(&context, scene, (64, 64), 1.0).unwrap();
    let image = paint(&scene).unwrap();
    assert_eq!(image.get_pixel(32, 32).0, [255; 4]);
    let _ = scene.write_component::<TestHudFadingBox, _>(object, |it| it.hidden = true);
    assert!(paint(&scene).is_none());
}

#[test]
fn a_slow_pass_does_not_use_up_the_time_for_images() {
    let (scene, _) = scene();
    let context = test_render_context();
    let mut capture = HudCapture::default();
    // Any pass takes longer than this, and the HUD has no image to wait for.
    let image = capture.paint_within(&context, &scene, (64, 64), 1.0, Duration::ZERO);
    assert!(image.unwrap().is_some());
}
