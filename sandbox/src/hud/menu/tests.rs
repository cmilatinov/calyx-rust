use super::*;
use crate::hud::ComponentTankHud;
use calyx_engine::scene::SceneHud;
use calyx_engine::ui::{UiInput, UiPoint, UiRect, UiSize};

/// Each screen keeps its buttons, and the main menu its sliders, apart and
/// inside every view a player can have.
#[test]
fn every_screens_controls_fit_the_view_and_do_not_overlap() {
    let mut scene = calyx_engine::test_support::test_scene();
    let tank = scene.create(None, None);
    scene.add_component(tank, crate::tank::ComponentTankController::default());
    scene.add_component(tank, crate::combat::ComponentCombatStats::default());
    scene.add_component(tank, ComponentTankHud::default());
    let state = scene.create(None, None);
    scene.add_component(state, ComponentGameState::default());
    for (screen, phase, actions) in [
        (
            MenuScreen::MainMenu,
            GamePhase::MainMenu,
            [MenuAction::Play, MenuAction::Quit],
        ),
        (
            MenuScreen::Lobby,
            GamePhase::Lobby,
            [MenuAction::Ready, MenuAction::MainMenu],
        ),
        (
            MenuScreen::GameOver,
            GamePhase::GameOver,
            [MenuAction::Rematch, MenuAction::MainMenu],
        ),
    ] {
        assert!(actions.contains(&screen.primary()));
        scene.write_component::<ComponentGameState, _>(state, |state| {
            state.phase = phase.as_u32();
        });
        for (width, height) in [
            (1280.0, 720.0),
            (960.0, 540.0),
            (2560.0, 1440.0),
            (640.0, 480.0),
        ] {
            let view = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(width, height));
            let frame = SceneHud::default()
                .frame(&scene, view, UiInput::default())
                .unwrap();
            let mut ids: Vec<_> = actions.iter().map(|action| action.element_id()).collect();
            if screen == MenuScreen::MainMenu {
                ids.extend(VolumeSlider::ALL.map(VolumeSlider::element_id));
            }
            let rects: Vec<_> = ids
                .iter()
                .map(|id| frame.layout.find(&(*id).into()).expect(id).rect)
                .collect();
            for (i, a) in rects.iter().enumerate() {
                assert!(
                    a.min.x >= 0.0 && a.min.y >= 0.0 && a.max.x <= width && a.max.y <= height,
                    "{} at {width}x{height}: {a:?}",
                    ids[i]
                );
                for b in &rects[..i] {
                    // Rows may touch, give or take a rounding.
                    let before = |a: f32, b: f32| a <= b + 1e-2;
                    let apart = before(a.max.x, b.min.x)
                        || before(b.max.x, a.min.x)
                        || before(a.max.y, b.min.y)
                        || before(b.max.y, a.min.y);
                    assert!(apart, "{} overlaps at {width}x{height}", ids[i]);
                }
            }
        }
    }
}
