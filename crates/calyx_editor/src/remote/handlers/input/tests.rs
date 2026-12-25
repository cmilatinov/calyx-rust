use super::*;
use crate::remote::runtime::tests::test_remote;

const SLOT: ResponseSlot = ResponseSlot {
    client: 1,
    request_id: 1,
};

fn move_in(space: CoordSpace) -> [InputEventSpec; 1] {
    [InputEventSpec::PointerMove {
        x: 0.5,
        y: 0.5,
        space,
    }]
}

#[test]
fn each_space_uses_its_own_panels_rect() {
    let mut remote = test_remote();
    let rect = |x| {
        Some(egui::Rect::from_min_size(
            egui::pos2(x, 0.0),
            egui::vec2(100.0, 100.0),
        ))
    };
    remote.last_game_rect = rect(0.0);
    remote.last_viewport_rect = rect(200.0);

    for (space, x) in [(CoordSpace::Game, 50.0), (CoordSpace::Viewport, 250.0)] {
        assert_eq!(
            inject_input(&mut remote, false, &SLOT, &move_in(space)),
            Ok(None)
        );
        assert_eq!(
            remote.runtime.take_scheduled_events(),
            [egui::Event::PointerMoved(egui::pos2(x, 50.0))]
        );
    }
}

#[test]
fn a_panel_that_was_never_drawn_refuses_its_space() {
    let mut remote = test_remote();
    let (kind, message) = inject_input(&mut remote, false, &SLOT, &move_in(CoordSpace::Game))
        .expect_err("the Game tab has no rect yet");
    assert_eq!(kind, ErrorKind::BadRequest);
    assert!(message.contains("focus_game"), "{message}");
}
