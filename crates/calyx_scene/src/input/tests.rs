use super::{
    release_buttons_without_focus, ActionMap, GamepadAxisBinding, GamepadButton, GamepadState,
    GamepadStickAxis, Input, InputBinding, InputState, ModifierBinding, DEFAULT_DEAD_ZONE,
};
use crate::assets::{Asset, LoadedAsset};
use crate::context::GameContext;
use crate::test_support::test_registries_with_assets;
use crate::ui::{FocusRequest, HudEvents, UiInput, UiPoint, UiRect};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Sense, Vec2};
use nalgebra_glm::vec2;
use uuid::Uuid;

fn binds_nothing(state: &InputState) -> bool {
    state
        .action_map
        .with(|map| map.actions.is_empty() && map.axes.is_empty())
}

#[test]
fn default_action_map_binds_nothing() {
    let map = ActionMap::default();
    assert!(map.actions.is_empty());
    assert!(map.axes.is_empty());
    assert!(binds_nothing(&InputState::default()));
}

#[test]
fn project_without_an_action_map_binds_nothing() {
    let dir = std::env::temp_dir().join(format!("calyx-input-empty-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let game = GameContext::new(test_registries_with_assets(vec![dir.clone()]));
    assert!(binds_nothing(&game.resources.input));
    drop(game);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn action_bindings_are_configurable() {
    let mut map = ActionMap::new();
    map.bind_action("shoot", InputBinding::Key(Key::Space));
    map.bind_action("shoot", InputBinding::Key(Key::Enter));

    assert_eq!(map.actions["shoot"].len(), 2);
}

#[test]
fn axis_bindings_are_configurable() {
    let mut map = ActionMap::new();
    map.bind_axis(
        "move_forward",
        InputBinding::Key(Key::W),
        InputBinding::Key(Key::S),
    );

    let axis = &map.axes["move_forward"];
    assert_eq!(axis.positive, Some(InputBinding::Key(Key::W)));
    assert_eq!(axis.negative, Some(InputBinding::Key(Key::S)));
}

#[test]
fn key_combos_store_exact_modifier_requirements() {
    let binding = InputBinding::key_combo(Key::S, Modifiers::CTRL);

    assert_eq!(
        binding,
        InputBinding::ModifiedKey {
            key: Key::S,
            modifiers: ModifierBinding::exact(Modifiers::CTRL),
        }
    );
}

#[test]
fn exact_modifier_bindings_reject_extra_modifiers() {
    let binding = ModifierBinding::exact(Modifiers::SHIFT);
    let shift_ctrl = Modifiers {
        shift: true,
        ctrl: true,
        ..Default::default()
    };

    assert!(binding.matches(Modifiers::SHIFT));
    assert!(!binding.matches(shift_ctrl));
}

#[test]
fn requiring_modifier_bindings_allow_extra_modifiers() {
    let binding = ModifierBinding::requiring(Modifiers::SHIFT);
    let shift_ctrl = Modifiers {
        shift: true,
        ctrl: true,
        ..Default::default()
    };

    assert!(binding.matches(Modifiers::SHIFT));
    assert!(binding.matches(shift_ctrl));
}

#[test]
fn action_maps_load_from_asset_files() {
    let asset_path = std::env::temp_dir().join(format!("calyx-input-{}.cxinput", Uuid::new_v4()));
    let mut map = ActionMap::new();
    map.bind_action("save", InputBinding::key_combo(Key::S, Modifiers::CTRL));
    serde_json::to_writer_pretty(
        std::fs::File::create(&asset_path).expect("failed to create action map asset"),
        &map,
    )
    .expect("failed to write action map asset");

    let loaded = LoadedAsset::<ActionMap>::from_json_file(
        &crate::test_support::test_registries(),
        &asset_path,
    )
    .expect("action map should load");

    assert_eq!(ActionMap::file_extensions(), &["cxinput"]);
    assert_eq!(loaded.asset.actions["save"].len(), 1);
    std::fs::remove_file(asset_path).expect("failed to remove temp action map asset");
}

fn pass(events: Vec<Event>, modifiers: Modifiers) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(100.0))),
        modifiers,
        events,
        ..Default::default()
    }
}

#[test]
fn pointer_state_is_read_only_while_input_is_active() {
    let ctx = egui::Context::default();
    let mut state = InputState::default();
    ctx.begin_pass(pass(
        vec![
            Event::PointerMoved(Pos2::new(20.0, 30.0)),
            Event::MouseMoved(Vec2::new(4.0, -2.0)),
        ],
        Modifiers::NONE,
    ));
    let active = Input::from_ctx(&ctx, None, &mut state, true);
    let inactive = Input::from_ctx(&ctx, None, &mut state, false);

    assert_eq!(active.pointer_pos(), Some(UiPoint::new(20.0, 30.0)));
    assert_eq!(active.pointer_motion(), vec2(4.0, -2.0));
    assert_eq!(active.surface_rect(), None);
    assert_eq!(active.drag_delta(PointerButton::Primary), None);
    assert_eq!(inactive.pointer_pos(), None);
    assert_eq!(inactive.pointer_motion(), vec2(0.0, 0.0));
    assert_eq!(inactive.scroll_delta(), vec2(0.0, 0.0));
    let _ = ctx.end_pass();
}

#[test]
fn drag_delta_reports_surface_drags_by_the_given_button() {
    let ctx = egui::Context::default();
    let mut state = InputState::default();
    let surface = Rect::from_min_max(Pos2::new(10.0, 20.0), Pos2::new(100.0, 90.0));
    let surface_rect = UiRect {
        min: UiPoint::new(10.0, 20.0),
        max: UiPoint::new(100.0, 90.0),
    };
    let mut frame = |events: Vec<Event>| {
        ctx.begin_pass(pass(events, Modifiers::NONE));
        let mut drags = None;
        egui::CentralPanel::default().show(&ctx, |ui| {
            let res = ui.interact(surface, ui.id().with("surface"), Sense::drag());
            let input = Input::from_ctx(&ctx, Some(&res), &mut state, true);
            assert_eq!(input.surface_rect(), Some(surface_rect));
            drags = Some((
                input.drag_delta(PointerButton::Secondary),
                input.drag_delta(PointerButton::Primary),
            ));
        });
        let _ = ctx.end_pass();
        drags.unwrap()
    };
    let button = |pos: Pos2, pressed: bool| Event::PointerButton {
        pos,
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };

    frame(vec![Event::PointerMoved(Pos2::new(50.0, 50.0))]);
    frame(vec![button(Pos2::new(50.0, 50.0), true)]);
    frame(vec![Event::PointerMoved(Pos2::new(70.0, 50.0))]);
    let (secondary, primary) = frame(vec![Event::PointerMoved(Pos2::new(80.0, 55.0))]);

    assert_eq!(secondary, Some(vec2(10.0, 5.0)));
    assert_eq!(primary, None);
}

#[test]
fn modifier_bindings_hold_while_their_modifiers_are_held() {
    let mut map = ActionMap::new();
    map.bind_action("boost", InputBinding::Modifier(Modifiers::CTRL));
    map.bind_axis(
        "vertical",
        InputBinding::Key(Key::Space),
        InputBinding::Modifier(Modifiers::SHIFT),
    );
    let ctx = egui::Context::default();
    let mut state = InputState::new(map);
    let ctrl_shift = Modifiers {
        ctrl: true,
        shift: true,
        ..Default::default()
    };

    ctx.begin_pass(pass(Vec::new(), ctrl_shift));
    let input = Input::from_ctx(&ctx, None, &mut state, true);
    assert!(input.action("boost").pressed());
    assert!(!input.action("boost").just_pressed());
    assert_eq!(input.axis("vertical"), -1.0);
    let _ = ctx.end_pass();

    ctx.begin_pass(pass(Vec::new(), Modifiers::NONE));
    let input = Input::from_ctx(&ctx, None, &mut state, true);
    assert!(!input.action("boost").pressed());
    assert_eq!(input.axis("vertical"), 0.0);
    let _ = ctx.end_pass();
}

fn hud_input(state: &mut InputState) -> UiInput {
    state.hud_input(&egui::Context::default(), true)
}

#[test]
fn the_hud_leaves_to_a_game_the_directions_it_binds() {
    use GamepadButton::{DPadLeft, DPadRight, South, West};
    let binds = |bind: &dyn Fn(&mut ActionMap)| {
        let mut map = ActionMap::new();
        bind(&mut map);
        let input = hud_input(&mut InputState::new(map));
        (input.game_binds_dpad, input.game_binds_left_stick)
    };
    let button = InputBinding::GamepadButton;
    let pair = |positive, negative| GamepadAxisBinding::Buttons { positive, negative };
    let stick = GamepadAxisBinding::stick;
    assert_eq!(binds(&|_| {}), (false, false));
    let action = |it| move |map: &mut ActionMap| map.bind_action("a", button(it));
    assert_eq!(binds(&action(DPadLeft)), (true, false));
    assert_eq!(binds(&action(South)), (false, false));
    let digital = |map: &mut ActionMap| map.bind_axis("x", button(South), button(DPadLeft));
    assert_eq!(binds(&digital), (true, false));
    let axis = |it| move |map: &mut ActionMap| map.bind_gamepad_axis("x", it);
    assert_eq!(binds(&axis(pair(West, DPadRight))), (true, false));
    assert_eq!(binds(&axis(pair(West, South))), (false, false));
    assert_eq!(binds(&axis(stick(GamepadStickAxis::LeftY))), (false, true));
    assert_eq!(
        binds(&axis(stick(GamepadStickAxis::RightX))),
        (false, false)
    );
}

#[test]
fn the_hud_gets_the_gamepad_only_while_the_game_has_it() {
    let mut state = InputState::default();
    let mut gamepad = GamepadState::default();
    gamepad.set_button(GamepadButton::South, true);
    state.set_gamepad(gamepad);
    let ctx = egui::Context::default();
    let mut presses = |focused, is_active| {
        ctx.begin_pass(RawInput {
            focused,
            ..pass(Vec::new(), Modifiers::NONE)
        });
        let input = state.hud_input(&ctx, is_active);
        let _ = ctx.end_pass();
        input.gamepad.button(GamepadButton::South).just_pressed()
    };
    assert!(presses(true, true));
    assert!(!presses(true, false));
    assert!(!presses(false, true));
}

#[test]
fn the_game_gets_nothing_the_hud_has_until_the_player_lets_go() {
    use GamepadButton::{DPadUp, East, North, South};
    let mut map = ActionMap::new();
    for (name, button) in [("a", South), ("b", East), ("y", North), ("up", DPadUp)] {
        map.bind_action(name, InputBinding::GamepadButton(button));
    }
    for (name, axis) in [
        ("move", GamepadStickAxis::LeftX),
        ("look", GamepadStickAxis::RightX),
    ] {
        map.bind_gamepad_axis(name, GamepadAxisBinding::stick(axis));
    }
    let mut state = InputState::new(map);
    let ctx = egui::Context::default();
    let mut frame = |hud_uses: bool, down: &[GamepadButton], stick: f32| {
        let mut gamepad = GamepadState::default();
        for button in down {
            gamepad.set_button(*button, true);
        }
        gamepad.set_stick(GamepadStickAxis::LeftX, stick);
        gamepad.set_stick(GamepadStickAxis::RightX, 1.0);
        ctx.begin_pass(pass(Vec::new(), Modifiers::NONE));
        state.set_gamepad(gamepad);
        state.set_hud_events(HudEvents {
            focus_keys_captured: hud_uses,
            ..Default::default()
        });
        let input = Input::from_ctx(&ctx, None, &mut state, true);
        assert_eq!(input.axis("look"), 1.0);
        let actions = ["a", "b", "y", "up"].into_iter().filter(|name| {
            let action = input.action(name);
            action.pressed() || action.just_pressed() || action.just_released()
        });
        let read = (actions.collect::<Vec<_>>(), input.axis("move"));
        let _ = ctx.end_pass();
        read
    };
    let all = [South, East, North, DPadUp];
    assert_eq!(frame(true, &all, 1.0), (vec!["y"], 0.0));
    // The HUD lets go of the gamepad while the player holds everything.
    assert_eq!(frame(false, &all, 1.0), (vec!["y"], 0.0));
    assert_eq!(frame(false, &[East], 0.6), (vec!["y"], 0.0));
    assert_eq!(frame(false, &[East], 0.2).0, [""; 0]);
    // A new press is the game's, also while another is still the HUD's.
    assert_eq!(frame(false, &[East, South], 1.0), (vec!["a"], 1.0));
    assert_eq!(frame(false, &[], 0.0), (vec!["a"], 0.0));
    assert_eq!(frame(false, &all, -1.0), (vec!["a", "b", "y", "up"], -1.0));
}

#[test]
fn a_number_field_has_the_right_stick_until_the_player_lets_go() {
    let mut map = ActionMap::new();
    let fire = GamepadButton::RightTrigger;
    map.bind_action("fire", InputBinding::GamepadButton(fire));
    let look = GamepadAxisBinding::stick(GamepadStickAxis::RightX);
    map.bind_gamepad_axis("look", look);
    let mut state = InputState::new(map);
    let ctx = egui::Context::default();
    let mut frame = |right_stick_captured: bool, held: f32| {
        let mut gamepad = GamepadState::default();
        gamepad.set_button(fire, held > 0.0);
        gamepad.set_stick(GamepadStickAxis::RightX, held);
        ctx.begin_pass(pass(Vec::new(), Modifiers::NONE));
        state.set_gamepad(gamepad);
        state.set_hud_events(HudEvents {
            right_stick_captured,
            ..Default::default()
        });
        let input = Input::from_ctx(&ctx, None, &mut state, true);
        let read = (input.axis("look"), input.action("fire").pressed());
        let _ = ctx.end_pass();
        read
    };
    assert_eq!(frame(true, 1.0), (0.0, false));
    assert_eq!(frame(false, 1.0), (0.0, false));
    assert_eq!(frame(false, 0.0), (0.0, false));
    assert_eq!(frame(false, 1.0), (1.0, true));
}

#[test]
fn the_hud_leaves_tab_to_a_game_that_binds_it() {
    let tab_with = |modifiers| InputBinding::key_combo(Key::Tab, modifiers);
    let game_binds_tab = |binding: InputBinding| {
        let mut map = ActionMap::new();
        map.bind_axis("side", InputBinding::Key(Key::D), binding);
        hud_input(&mut InputState::new(map)).game_binds_tab
    };
    assert!(game_binds_tab(InputBinding::Key(Key::Tab)));
    assert!(game_binds_tab(tab_with(Modifiers::SHIFT)));
    // The HUD does not use Ctrl+Tab, so binding it reserves nothing.
    assert!(!game_binds_tab(tab_with(Modifiers::CTRL)));
    assert!(!game_binds_tab(InputBinding::Key(Key::A)));
}

#[test]
fn a_hud_frame_takes_the_last_focus_request_once() {
    let mut state = InputState::default();
    state.clear_hud_focus();
    state.focus_hud("chat");
    let request = |state: &mut InputState| hud_input(state).focus_request;
    assert_eq!(
        request(&mut state),
        Some(FocusRequest::Focus("chat".into()))
    );
    assert_eq!(request(&mut state), None);
}

#[test]
fn an_action_map_saved_before_gamepads_loads_and_saves_unchanged() {
    let saved = serde_json::json!({
        "actions": {
            "shoot": [{ "PointerButton": "Primary" }, { "Key": "Space" }],
            "save": [{
                "ModifiedKey": {
                    "key": "S",
                    "modifiers": {
                        "modifiers": {
                            "alt": false,
                            "ctrl": true,
                            "shift": false,
                            "mac_cmd": false,
                            "command": false
                        },
                        "allow_extra": false
                    }
                }
            }]
        },
        "axes": {
            "move_forward": { "positive": { "Key": "W" }, "negative": { "Key": "S" } }
        }
    });

    let map: ActionMap = serde_json::from_value(saved.clone()).unwrap();

    let axis = &map.axes["move_forward"];
    assert_eq!(axis.positive, Some(InputBinding::Key(Key::W)));
    assert_eq!(axis.negative, Some(InputBinding::Key(Key::S)));
    assert!(axis.gamepad.is_empty());
    assert_eq!(
        map.actions["shoot"],
        [
            InputBinding::PointerButton(PointerButton::Primary),
            InputBinding::Key(Key::Space),
        ]
    );
    assert_eq!(serde_json::to_value(&map).unwrap(), saved);
}

#[test]
fn gamepad_bindings_load_from_a_saved_map() {
    let map: ActionMap = serde_json::from_value(serde_json::json!({
        "actions": { "jump": [{ "GamepadButton": "South" }] },
        "axes": {
            "look": { "gamepad": [
                { "Stick": { "axis": "RightX", "dead_zone": 0.3 } },
                { "Stick": { "axis": "LeftX" } },
                { "Buttons": { "positive": "DPadRight", "negative": "DPadLeft" } }
            ] }
        }
    }))
    .unwrap();

    assert_eq!(
        map.actions["jump"],
        [InputBinding::GamepadButton(GamepadButton::South)]
    );
    let axis = &map.axes["look"];
    assert_eq!((&axis.positive, &axis.negative), (&None, &None));
    assert_eq!(
        axis.gamepad,
        [
            GamepadAxisBinding::Stick {
                axis: GamepadStickAxis::RightX,
                dead_zone: 0.3,
            },
            GamepadAxisBinding::Stick {
                axis: GamepadStickAxis::LeftX,
                dead_zone: DEFAULT_DEAD_ZONE,
            },
            GamepadAxisBinding::Buttons {
                positive: GamepadButton::DPadRight,
                negative: GamepadButton::DPadLeft,
            },
        ]
    );
}

#[test]
fn gamepad_input_is_ignored_while_the_window_is_not_focused() {
    let mut map = ActionMap::new();
    map.bind_action("jump", InputBinding::GamepadButton(GamepadButton::South));
    map.bind_gamepad_axis("look", GamepadAxisBinding::stick(GamepadStickAxis::RightX));
    let mut state = InputState::new(map);
    let mut gamepad = GamepadState::default();
    gamepad.set_button(GamepadButton::South, true);
    gamepad.set_stick(GamepadStickAxis::RightX, 1.0);
    let ctx = egui::Context::default();
    let mut frame = |focused| {
        ctx.begin_pass(RawInput {
            focused,
            ..pass(Vec::new(), Modifiers::NONE)
        });
        state.set_gamepad(gamepad);
        let input = Input::from_ctx(&ctx, None, &mut state, true);
        let read = (input.action("jump").pressed(), input.axis("look"));
        let _ = ctx.end_pass();
        read
    };

    assert_eq!(frame(false), (false, 0.0));
    assert_eq!(frame(true), (true, 1.0));
}

#[test]
fn a_mouse_button_is_released_when_the_window_loses_the_focus() {
    let mut map = ActionMap::new();
    map.bind_action("shoot", InputBinding::PointerButton(PointerButton::Primary));
    map.bind_action("aim", InputBinding::PointerButton(PointerButton::Secondary));
    let mut state = InputState::new(map);
    let ctx = egui::Context::default();
    let button = |button, pressed| Event::PointerButton {
        pos: Pos2::new(5.0, 5.0),
        button,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let mut frame = |focused, events| {
        let mut raw = RawInput {
            focused,
            ..pass(events, Modifiers::NONE)
        };
        release_buttons_without_focus(&ctx, &mut raw);
        ctx.begin_pass(raw);
        let input = Input::from_ctx(&ctx, None, &mut state, true);
        let actions = ["shoot", "aim"].map(|name| input.action(name));
        let read = (
            actions.map(|it| it.pressed()),
            actions.map(|it| it.just_released()),
            input.has_focus(),
        );
        let _ = ctx.end_pass();
        read
    };

    let press = vec![button(PointerButton::Primary, true)];
    assert_eq!(frame(true, press), ([true, false], [false; 2], true));
    // Both that was held before and that was pressed in the same frame.
    let lost = vec![
        button(PointerButton::Secondary, true),
        Event::WindowFocused(false),
    ];
    assert_eq!(frame(false, lost), ([false; 2], [true; 2], false));
    // The window may hear of the button after all, also once the player is back. It was
    // released already.
    let late = vec![button(PointerButton::Primary, false)];
    assert_eq!(frame(false, late), ([false; 2], [false; 2], false));
    let back = vec![
        Event::WindowFocused(true),
        button(PointerButton::Secondary, false),
    ];
    assert_eq!(frame(true, back), ([false; 2], [false; 2], true));
    // Nothing is held until the player presses the button again.
    let press = vec![button(PointerButton::Primary, true)];
    assert_eq!(frame(true, press), ([true, false], [false; 2], true));
    let release = vec![button(PointerButton::Primary, false)];
    assert_eq!(frame(true, release), ([false; 2], [true, false], true));
}

#[test]
fn a_button_is_released_where_the_pointer_left_the_window() {
    let ctx = egui::Context::default();
    let frame = |events| {
        let mut raw = pass(events, Modifiers::NONE);
        release_buttons_without_focus(&ctx, &mut raw);
        ctx.begin_pass(raw);
        let _ = ctx.end_pass();
        ctx.input(|input| {
            let released = input.pointer.button_released(PointerButton::Primary);
            (
                released,
                input.pointer.interact_pos(),
                input.pointer.latest_pos(),
            )
        })
    };
    let at = Pos2::new(5.0, 6.0);
    let press = Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    };
    frame(vec![press]);
    assert_eq!(frame(vec![Event::PointerGone]), (false, Some(at), None));
    let lost = frame(vec![Event::WindowFocused(false)]);
    assert_eq!(lost, (true, Some(at), None));
}

/// Runs a frame of a host whose window is `focused`, and returns the cursor grabs it
/// asked the window for and the cursor it shows.
fn mouse_frame(
    ctx: &egui::Context,
    state: &mut InputState,
    focused: bool,
    is_active: bool,
) -> (Vec<egui::CursorGrab>, egui::CursorIcon) {
    ctx.begin_pass(RawInput {
        focused,
        ..pass(Vec::new(), Modifiers::NONE)
    });
    state.apply_mouse_capture(ctx, is_active);
    let output = ctx.end_pass();
    let grabs = output.viewport_output[&egui::ViewportId::ROOT]
        .commands
        .iter()
        .filter_map(|command| match command {
            egui::ViewportCommand::CursorGrab(grab) => Some(*grab),
            _ => None,
        })
        .collect();
    (grabs, output.platform_output.cursor_icon)
}

#[test]
fn the_mouse_is_captured_for_as_long_as_the_game_asks() {
    use egui::{CursorGrab, CursorIcon};
    let ctx = egui::Context::default();
    let mut state = InputState::default();
    assert_eq!(
        mouse_frame(&ctx, &mut state, true, true),
        (vec![], CursorIcon::Default)
    );
    state.capture_mouse();
    assert_eq!(
        mouse_frame(&ctx, &mut state, true, true),
        (
            vec![CursorGrab::Confined, CursorGrab::Locked],
            CursorIcon::None
        )
    );
    // The window is told once, and the cursor is hidden in every frame.
    state.capture_mouse();
    assert_eq!(
        mouse_frame(&ctx, &mut state, true, true),
        (vec![], CursorIcon::None)
    );
    assert!(state.mouse_is_captured());
    assert_eq!(
        mouse_frame(&ctx, &mut state, true, true),
        (vec![CursorGrab::None], CursorIcon::Default)
    );
    assert!(!state.mouse_is_captured());
}

#[test]
fn the_mouse_is_free_without_the_input_or_the_window() {
    let ctx = egui::Context::default();
    for (focused, is_active) in [(false, true), (true, false)] {
        let mut state = InputState::default();
        state.capture_mouse();
        mouse_frame(&ctx, &mut state, true, true);
        assert!(state.mouse_is_captured());
        state.capture_mouse();
        let (grabs, _) = mouse_frame(&ctx, &mut state, focused, is_active);
        assert_eq!(grabs, [egui::CursorGrab::None]);
        // A request of a frame that could not have it does not wait for a later one.
        assert_eq!(mouse_frame(&ctx, &mut state, true, true).0, []);
    }
}
