use super::*;
use egui::{Event, RawInput};

#[test]
fn editor_camera_map_flies_with_keys_and_modifiers() {
    let ctx = egui::Context::default();
    let mut state = InputState::new(EditorCamera::action_map());
    let key = |key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    ctx.begin_pass(RawInput {
        modifiers: Modifiers {
            ctrl: true,
            shift: true,
            ..Default::default()
        },
        events: vec![key(Key::W), key(Key::A)],
        ..Default::default()
    });
    let input = Input::from_ctx(&ctx, None, &mut state, true);

    assert_eq!(input.axis(MOVE_FORWARD), 1.0);
    assert_eq!(input.axis(MOVE_RIGHT), -1.0);
    assert_eq!(input.axis(MOVE_UP), -1.0);
    assert!(input.action(BOOST).pressed());
    let _ = ctx.end_pass();
}

/// The rotation of a camera after the same right drag, in frames of
/// `frame_seconds`.
fn rotation_after_a_drag(frame_seconds: f32) -> UnitQuaternion<f32> {
    let ctx = egui::Context::default();
    let mut camera = EditorCamera::default();
    let mut time = Time::default();
    time.static_delta_time = frame_seconds;
    let button = |pressed| Event::PointerButton {
        pos: egui::pos2(100.0, 100.0),
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let to = |x, y| Event::PointerMoved(egui::pos2(x, y));
    for events in [
        vec![to(100.0, 100.0)],
        vec![button(true)],
        vec![to(140.0, 100.0)],
        vec![to(180.0, 130.0)],
    ] {
        ctx.begin_pass(RawInput {
            events,
            ..Default::default()
        });
        egui::CentralPanel::default().show(&ctx, |ui| {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0));
            let response = ui.interact(rect, ui.id().with("view"), egui::Sense::drag());
            let mut state = std::mem::take(&mut camera.input);
            let input = Input::from_ctx(&ctx, Some(&response), &mut state, true);
            camera.update(&time, &input);
            camera.input = state;
        });
        let _ = ctx.end_pass();
    }
    camera.transform.rotation
}

#[test]
fn a_drag_turns_the_camera_as_far_at_any_frame_rate() {
    let start = EditorCamera::default().transform.rotation;
    let fast = rotation_after_a_drag(1.0 / 240.0);
    let slow = rotation_after_a_drag(1.0 / 10.0);

    assert!(fast.angle_to(&start) > 0.1, "the drag should turn it");
    assert!(fast.angle_to(&slow) < 1e-4, "{fast} against {slow}");
}

#[test]
fn look_at_faces_the_target_and_flying_turns_from_there() {
    let mut camera = EditorCamera::default();
    camera.transform.position = Vec3::new(0.0, 2.0, 0.0);
    assert!(camera.look_at(&Vec3::new(3.0, 2.0, 4.0)));
    let forward = camera.transform.forward();
    assert!(
        (forward - Vec3::new(0.6, 0.0, 0.8)).magnitude() < 1e-5,
        "{forward}"
    );
    // The angles flying starts from match the new rotation.
    let rebuilt = UnitQuaternion::from_euler_angles(camera.rotation.x, camera.rotation.y, 0.0);
    assert!(rebuilt.angle_to(&camera.transform.rotation) < 1e-4);

    let before = camera.transform;
    assert!(!camera.look_at(&Vec3::new(0.0, 2.0, 0.0)));
    assert_eq!(camera.transform.rotation, before.rotation);
}

#[test]
fn look_at_straight_down_or_up_stays_upright_at_the_flying_pitch_limit() {
    for (target, pitch) in [(-10.0, 89.0f32), (10.0, -89.0)] {
        let mut camera = EditorCamera::default();
        camera.transform.position = Vec3::zeros();
        assert!(camera.look_at(&Vec3::new(0.0, target, 0.0)));
        let forward = camera.transform.forward();
        assert!(forward.iter().all(|v| v.is_finite()), "{forward}");
        assert!(
            (forward.y.abs() - 89f32.to_radians().sin()).abs() < 1e-4,
            "{forward}"
        );
        assert_eq!(forward.y.signum(), target.signum());
        assert!((camera.rotation.x - pitch.to_radians()).abs() < 1e-5);
        assert!(camera.transform.right().y.abs() < 1e-5, "no roll");
    }
}
