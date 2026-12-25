use super::*;
use crate::test_support::test_registries;
use crate::ui::{Easing, Motion, Transition};

/// A white box that fades in and out over a second.
#[component(uuid = "6d0f3b52-9a1e-4c77-8f24-b1c5e07a9d38", hooks(Hud))]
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
fn the_hud_of_the_last_component_still_leaves_when_it_goes_away() {
    let (mut scene, object) = scene();
    let mut hud = SceneHud::default();
    let mut alpha = |scene: &Scene, delta_time| {
        let input = UiInput {
            delta_time,
            ..Default::default()
        };
        let frame = hud.frame(scene, viewport(), input)?;
        match frame.paint_commands[..] {
            [PaintCommand::FillRect { color, .. }] => Some(color.a),
            _ => panic!("{:?}", frame.paint_commands),
        }
    };
    assert_eq!(alpha(&scene, 0.5), Some(128));
    assert_eq!(alpha(&scene, 0.5), Some(255));
    let _ = scene.write_component::<TestHudFadingBox, _>(object, |it| it.hidden = true);
    assert_eq!(alpha(&scene, 0.5), Some(128));
    assert_eq!(alpha(&scene, 0.5), None);
}
