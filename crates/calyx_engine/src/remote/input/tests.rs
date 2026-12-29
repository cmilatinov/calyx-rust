use super::*;
use crate::remote::runtime::tests::test_runtime;
use nalgebra_glm::Vec2;

const GAME_RECT: egui::Rect =
    egui::Rect::from_min_max(egui::pos2(100.0, 100.0), egui::pos2(500.0, 400.0));

/// Every normalized space covers [`GAME_RECT`].
fn game_rect(_: CoordSpace) -> Result<egui::Rect, CommandError> {
    Ok(GAME_RECT)
}

#[test]
fn oversized_waits_are_rejected_instead_of_allocating() {
    let events = [InputEventSpec::Wait { frames: u32::MAX }];
    let (kind, message) = compile_input_events(&events, game_rect)
        .expect_err("an unbounded wait must not allocate a bucket per frame");
    assert_eq!(kind, ErrorKind::BadRequest);
    assert!(message.contains("frames"), "unexpected message: {message}");
}

#[test]
fn oversized_key_holds_are_rejected() {
    let events = [InputEventSpec::KeyPress {
        key: "W".to_string(),
        hold_frames: Some(u32::MAX),
        modifiers: None,
    }];
    let (kind, _) = compile_input_events(&events, game_rect)
        .expect_err("an unbounded hold must not allocate a bucket per frame");
    assert_eq!(kind, ErrorKind::BadRequest);
}

#[test]
fn key_press_schedules_the_release_after_the_hold() {
    let events = [InputEventSpec::KeyPress {
        key: "W".to_string(),
        hold_frames: Some(3),
        modifiers: None,
    }];
    let buckets = compile_input_events(&events, game_rect).expect("script should compile");
    assert_eq!(buckets.len(), 4, "press at 0, release at 3");
    assert_eq!(buckets[0].len(), 1);
    assert_eq!(buckets[3].len(), 1);
    assert!(buckets[1].is_empty() && buckets[2].is_empty());
}

#[test]
fn key_press_holds_its_modifiers() {
    let events: Vec<InputEventSpec> =
        serde_json::from_str(r#"[{"type":"key_press","key":"Z","modifiers":{"ctrl":true}}]"#)
            .expect("script should parse");
    let buckets = compile_input_events(&events, game_rect).expect("script should compile");
    let keys: Vec<(egui::Key, bool, egui::Modifiers)> = buckets
        .iter()
        .flatten()
        .filter_map(|event| match event {
            egui::Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } => Some((*key, *pressed, *modifiers)),
            _ => None,
        })
        .collect();
    let ctrl = egui::Modifiers {
        ctrl: true,
        command: true,
        ..Default::default()
    };
    assert_eq!(
        keys,
        [(egui::Key::Z, true, ctrl), (egui::Key::Z, false, ctrl)]
    );
}

/// An action with a modifier asks which ones the frame holds, and not the event.
#[test]
fn the_frames_of_a_key_hold_its_modifiers() {
    let press = r#"[{"type":"key_press","key":"F2","modifiers":{"shift":true},"hold_frames":3}]"#;
    let script: Vec<InputEventSpec> = serde_json::from_str(press).expect("script should parse");
    let mut runtime = test_runtime();
    let buckets = compile_input_events(&script, game_rect).expect("script should compile");
    runtime.schedule_events(buckets);
    let frames = [(); 5].map(|()| {
        let mut raw = egui::RawInput::default();
        runtime.inject_scheduled_events(&mut raw);
        (raw.events.len(), raw.modifiers)
    });
    let (shift, none) = (egui::Modifiers::SHIFT, egui::Modifiers::NONE);
    let held = (0, shift);
    assert_eq!(frames, [(1, shift), held, held, (1, shift), (0, none)]);
}

#[test]
fn a_trailing_wait_extends_the_schedule() {
    let events = [
        InputEventSpec::KeyDown {
            key: "W".to_string(),
            modifiers: None,
        },
        InputEventSpec::Wait { frames: 4 },
    ];
    let buckets = compile_input_events(&events, game_rect).expect("script should compile");
    // The response must not land before the waited-out frames elapse.
    assert_eq!(buckets.len(), 4);
    assert_eq!(buckets[0].len(), 1);
}

/// A press, two moves and a release, written without waits as an agent
/// would send a drag.
fn drag_script(button: PointerButtonSpec) -> Vec<InputEventSpec> {
    let space = CoordSpace::Game;
    vec![
        InputEventSpec::PointerDown {
            x: 0.5,
            y: 0.5,
            button,
            space,
        },
        InputEventSpec::PointerMove {
            x: 0.55,
            y: 0.5,
            space,
        },
        InputEventSpec::PointerMove {
            x: 0.6,
            y: 0.5,
            space,
        },
        InputEventSpec::PointerUp {
            x: 0.6,
            y: 0.5,
            button,
            space,
        },
    ]
}

/// What the game saw of one frame of a scripted drag.
#[derive(Debug)]
struct DragFrame {
    held: bool,
    action_pressed: bool,
    drag: Option<Vec2>,
}

/// Feeds `script` through the remote schedule into egui frame by frame, as
/// a host's raw-input hook does, over a surface that senses clicks and
/// drags as a game view's does, and reads the game's [`Input`] each frame.
fn run_drag(script: &[InputEventSpec], button: egui::PointerButton) -> Vec<DragFrame> {
    use crate::input::{ActionMap, Input, InputBinding, InputState};

    let mut runtime = test_runtime();
    let buckets = compile_input_events(script, game_rect).expect("script should compile");
    let done_at_hook = runtime.schedule_events(buckets);

    let mut action_map = ActionMap::new();
    action_map.bind_action("orbit", InputBinding::PointerButton(button));
    let mut state = InputState::new(action_map);
    let ctx = egui::Context::default();
    let mut time = 0.0;
    let mut frame = |events: Vec<egui::Event>| {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            time: Some(time),
            events,
            ..Default::default()
        };
        time += 1.0 / 60.0;
        let mut seen = None;
        let _ = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let surface = ui.interact(
                    GAME_RECT,
                    ui.id().with("game"),
                    egui::Sense::click_and_drag(),
                );
                let input = Input::from_ctx(ctx, Some(&surface), &mut state, true);
                seen = Some(DragFrame {
                    held: ctx.input(|input| input.pointer.button_down(button)),
                    action_pressed: input.action("orbit").pressed(),
                    drag: input.drag_delta(button),
                });
            });
        });
        seen.expect("the surface was drawn")
    };
    // The game view is on screen before a script reaches it, so egui knows
    // where the surface is when the press lands.
    frame(Vec::new());
    let mut frames = Vec::new();
    while runtime.hooks_run <= done_at_hook {
        frames.push(frame(runtime.take_scheduled_events()));
    }
    frames
}

#[test]
fn pointer_events_without_waits_take_a_frame_each() {
    let buckets = compile_input_events(&drag_script(PointerButtonSpec::Secondary), game_rect)
        .expect("script should compile");
    let kinds: Vec<Vec<&str>> = buckets
        .iter()
        .map(|events| {
            events
                .iter()
                .map(|event| match event {
                    egui::Event::PointerMoved(_) => "move",
                    egui::Event::PointerButton { pressed: true, .. } => "press",
                    egui::Event::PointerButton { pressed: false, .. } => "release",
                    _ => "other",
                })
                .collect()
        })
        .collect();
    assert_eq!(
        kinds,
        [
            vec!["move", "press"],
            vec!["move"],
            vec!["move"],
            vec!["move"],
            vec!["release"],
        ]
    );
}

#[test]
fn a_scripted_click_after_a_move_comes_on_the_next_frame() {
    let events = [
        InputEventSpec::PointerMove {
            x: 0.5,
            y: 0.5,
            space: CoordSpace::Game,
        },
        InputEventSpec::Click {
            x: 0.5,
            y: 0.5,
            button: PointerButtonSpec::Primary,
            space: CoordSpace::Game,
        },
        InputEventSpec::KeyDown {
            key: "W".to_string(),
            modifiers: None,
        },
    ];
    let buckets = compile_input_events(&events, game_rect).expect("script should compile");
    assert_eq!(buckets.len(), 3);
    assert_eq!(buckets[0].len(), 1, "the move alone");
    assert_eq!(
        buckets[1].len(),
        3,
        "the click's move and press, then the key the cursor followed"
    );
    assert_eq!(buckets[2].len(), 1, "the click's release");
}

fn assert_drag_reaches_the_game(spec: PointerButtonSpec, button: egui::PointerButton) {
    let frames = run_drag(&drag_script(spec), button);
    // Frame 0 presses; frames 1 and 2 move 20 points each; frame 3 moves to
    // where the pointer already is; frame 4 releases.
    assert!(frames[0].held && frames[0].action_pressed, "{frames:#?}");
    for frame in &frames[1..4] {
        assert!(frame.held, "button held during the motion: {frames:#?}");
        assert!(
            frame.action_pressed,
            "bound action held during the motion: {frames:#?}"
        );
    }
    let dragged = frames.iter().filter_map(|frame| frame.drag).sum::<Vec2>();
    assert_eq!(dragged, Vec2::new(40.0, 0.0), "{frames:#?}");
    let last = frames.last().unwrap();
    assert!(
        !last.held && !last.action_pressed && last.drag.is_none(),
        "{frames:#?}"
    );
}

#[test]
fn a_scripted_secondary_drag_reaches_the_game_as_a_held_drag() {
    assert_drag_reaches_the_game(PointerButtonSpec::Secondary, egui::PointerButton::Secondary);
}

#[test]
fn a_scripted_middle_drag_reaches_the_game_as_a_held_drag() {
    assert_drag_reaches_the_game(PointerButtonSpec::Middle, egui::PointerButton::Middle);
}

#[test]
fn a_space_without_a_rect_refuses_the_script_and_schedules_nothing() {
    let mut runtime = test_runtime();
    let slot = ResponseSlot {
        client: 1,
        request_id: 1,
    };
    let refuse = |space| Err((ErrorKind::BadRequest, format!("no {space:?} rect")));
    let moves_in = |space| {
        [InputEventSpec::PointerMove {
            x: 0.5,
            y: 0.5,
            space,
        }]
    };

    assert_eq!(
        runtime.inject_input(&slot, &moves_in(CoordSpace::Game), refuse),
        Err((ErrorKind::BadRequest, "no Game rect".to_string()))
    );
    assert!(runtime.pending.is_empty() && runtime.input_schedule.is_empty());

    assert_eq!(
        runtime.inject_input(&slot, &moves_in(CoordSpace::Window), refuse),
        Ok(None),
        "window coordinates need no rect"
    );
    assert_eq!(runtime.pending.len(), 1);
}
