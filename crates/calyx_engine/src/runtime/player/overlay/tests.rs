use super::*;
use crate as calyx_engine;
use crate::component;
use crate::component::{ComponentEventContext, ComponentID, ComponentUpdate, HookTarget};
use crate::context::GameContext;
use crate::input::Input;
use crate::resource::Resources;
use crate::runtime::player::remote::tests::{HalfViewButton, Player};
use crate::test_support::TestAssets;
use egui::{pos2, vec2, Modifiers};
use serde_json::json;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Where the view and the button of the HUD are in the test's window of 1000 x 2000 points:
/// the view starts at 428, and the button ends at 500.
const ON_BOTH: Pos2 = pos2(450.0, 20.0);
const ON_BUTTON: Pos2 = pos2(100.0, 100.0);
const ON_GAME: Pos2 = pos2(420.0, 5.0);

/// What the game saw of the pointer.
#[component(uuid = "a3fd6a3a-6d57-4f1c-9b43-3a5d0c2a7a35", hooks(Update))]
#[derive(Default)]
struct PointerWatcher {
    presses: u32,
    releases: u32,
    is_down: bool,
    scrolled: f32,
    x: f32,
}

impl ComponentUpdate for PointerWatcher {
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        _resources: &mut Resources,
        input: &Input,
    ) {
        let fire = input.action("fire");
        let _ = this.write(ctx.scene, |watcher| {
            watcher.presses += u32::from(fire.just_pressed());
            watcher.releases += u32::from(fire.just_released());
            watcher.is_down = fire.pressed();
            watcher.scrolled += input.scroll_delta().y;
            watcher.x = input.pointer_pos().map_or(-1.0, |position| position.x);
        });
    }
}

/// A player from `package` whose HUD has a [`HalfViewButton`].
fn player(assets: &TestAssets, package: Option<BuildKind>) -> Player {
    let mut game = GameContext::new(assets.registries());
    let scene = game.scenes.current_scene_mut();
    let watcher = ComponentID {
        name: "Watcher".into(),
        ..Default::default()
    };
    let watcher = scene.create(Some(watcher), None);
    scene.add_component(watcher, PointerWatcher::default());
    let hud = ComponentID {
        name: "Hud".into(),
        ..Default::default()
    };
    let hud = scene.create(Some(hud), None);
    scene.add_component(hud, HalfViewButton::default());
    let mut player = Player::with_game(game)
        .with_profiler()
        .with_overlay(package);
    player.window = vec2(1000.0, 2000.0);
    player.frame();
    player
}

/// Presses `key` for one frame, and shows what that changed.
fn press_key(player: &mut Player, key: Key) {
    for pressed in [true, false] {
        player.events.push(Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        player.frame();
    }
    // The first recorded frame ends with the start of the next.
    for _ in 0..3 {
        player.frame();
    }
}

fn move_to(player: &mut Player, position: Pos2) {
    player.events.push(Event::PointerMoved(position));
    player.frame();
}

/// Moves the pointer to `position` and presses or releases the primary button there.
fn button(player: &mut Player, position: Pos2, pressed: bool) {
    move_to(player, position);
    player.events.push(Event::PointerButton {
        pos: position,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    player.frame();
}

fn click(player: &mut Player, position: Pos2) {
    button(player, position, true);
    button(player, position, false);
    player.frame();
}

fn scroll(player: &mut Player, position: Pos2) {
    move_to(player, position);
    player.events.push(Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta: vec2(0.0, -3.0),
        modifiers: Modifiers::NONE,
    });
    for _ in 0..3 {
        player.frame();
    }
}

fn texts(player: &Player) -> Vec<String> {
    let texts = player.texts.iter();
    texts.map(|(text, _)| text.clone()).collect()
}

/// Where the first text is that begins with `start`.
fn text_at(player: &Player, start: &str) -> Option<Pos2> {
    let mut texts = player.texts.iter();
    texts.find_map(|(text, at)| text.starts_with(start).then_some(*at + vec2(3.0, 3.0)))
}

fn shows(player: &Player, start: &str) -> bool {
    text_at(player, start).is_some()
}

fn watcher(player: &mut Player) -> PointerWatcher {
    let get = json!({"cmd": "get_component", "object": "Watcher", "component": "PointerWatcher"});
    serde_json::from_value(player.ok(get)).unwrap()
}

fn button_clicks(player: &mut Player) -> u32 {
    let get = json!({"cmd": "get_component", "object": "Hud", "component": "HalfViewButton"});
    let button: HalfViewButton = serde_json::from_value(player.ok(get)).unwrap();
    button.clicks
}

#[test]
fn f3_shows_the_compact_view_then_the_detailed_one_then_none() {
    let assets = TestAssets::engine();
    let mut player = player(&assets, None);
    assert!(!shows(&player, "Profiler"));

    // As `calyx_ctl --player input key F3 --hold-frames 5` sends it.
    let key = json!([{"type": "key_press", "key": "F3", "hold_frames": 5}]);
    player.ok(json!({"cmd": "inject_input", "events": key}));
    for expected in [
        "Profiler",
        "Frame (",
        "CPU (main thread)",
        "GPU",
        "95th percentile",
        "99th",
        "1000x2000 pixels, ",
        "GPU timing: ",
    ] {
        assert!(shows(&player, expected), "{expected}: {:?}", player.texts);
    }
    let note = texts(&player)
        .into_iter()
        .find(|text| text.contains("pixels"));
    assert!(note.unwrap().ends_with("optimized build, vertical sync on"));
    assert!(!shows(&player, "Slowest frames") && !shows(&player, "Scope"));
    assert!(!shows(&player, "Draw calls"));

    press_key(&mut player, Key::F3);
    for expected in [
        "Frame (",
        "1000x2000",
        "Counters (average)",
        "Draw calls",
        "Slowest frames",
        "Reset",
        "Scope",
        "CPU: ",
    ] {
        assert!(shows(&player, expected), "{expected}: {:?}", player.texts);
    }
    // The next report has the scope of the view's own work.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !shows(&player, "Profiler overlay") {
        assert!(Instant::now() < deadline, "{:?}", player.texts);
        player.frame();
    }

    press_key(&mut player, Key::F3);
    assert_eq!(texts(&player), Vec::<String>::new());
}

#[test]
fn a_release_package_has_no_view() {
    let assets = TestAssets::engine();
    let mut released = player(&assets, Some(BuildKind::Release));
    press_key(&mut released, Key::F3);
    assert_eq!(texts(&released), Vec::<String>::new());
    assert!(!profiler::capture_requested());
    drop(released);

    let mut debug = player(&assets, Some(BuildKind::Debug));
    press_key(&mut debug, Key::F3);
    assert!(shows(&debug, "Profiler"));
}

#[test]
fn an_open_view_records_and_a_closed_one_leaves_other_recording_on() {
    let assets = TestAssets::engine();
    let mut player = player(&assets, None);
    for others_record in [false, true] {
        profiler::set_capture(others_record);
        press_key(&mut player, Key::F3);
        assert!(profiler::is_capturing());
        press_key(&mut player, Key::F3);
        assert!(profiler::is_capturing());
        press_key(&mut player, Key::F3);
        assert_eq!(profiler::is_capturing(), others_record);
    }
    profiler::set_capture(false);
}

#[test]
fn f4_holds_the_numbers_while_the_game_and_the_recording_go_on() {
    let assets = TestAssets::engine();
    let mut player = player(&assets, None);
    press_key(&mut player, Key::F3);
    press_key(&mut player, Key::F4);
    assert!(shows(&player, "Profiler (frozen)"));
    let frozen = texts(&player);
    let updates = player.counter().updates;
    let recorded = || profiler::report(1).first_frame;
    let first = recorded();
    // Longer than the time between two reports.
    std::thread::sleep(Duration::from_millis(300));
    for _ in 0..5 {
        player.frame();
    }
    assert_eq!(texts(&player), frozen);
    assert!(player.counter().updates > updates && recorded() > first);

    press_key(&mut player, Key::F4);
    assert!(!shows(&player, "Profiler (frozen)"));
    let shown = texts(&player);
    let same = shown.iter().filter(|text| frozen.contains(text));
    assert!(same.count() < frozen.len() - 1, "{shown:?}");
}

#[test]
fn clicks_and_the_wheel_over_the_detailed_view_stay_out_of_the_game() {
    let assets = TestAssets::engine();
    let mut player = player(&assets, None);
    press_key(&mut player, Key::F3);
    // The compact view takes no input.
    click(&mut player, ON_BOTH);
    let seen = watcher(&mut player);
    assert_eq!((seen.presses, seen.releases), (1, 1));
    assert_eq!(button_clicks(&mut player), 1);

    press_key(&mut player, Key::F3);
    click(&mut player, ON_BOTH);
    scroll(&mut player, ON_BOTH);
    // A drag from the view ends over the game.
    button(&mut player, ON_BOTH, true);
    button(&mut player, ON_BUTTON, false);
    let seen = watcher(&mut player);
    assert_eq!((seen.presses, seen.releases), (1, 1));
    assert_eq!(seen.scrolled, 0.0);
    assert_eq!(seen.x, ON_BUTTON.x, "the game knows where the pointer is");
    assert_eq!(button_clicks(&mut player), 1);

    // Beside the view everything is the game's.
    click(&mut player, ON_BUTTON);
    scroll(&mut player, ON_GAME);
    let seen = watcher(&mut player);
    assert_eq!((seen.presses, seen.releases), (2, 2));
    assert!(seen.scrolled < 0.0);
    assert_eq!(button_clicks(&mut player), 2);
}

#[test]
fn a_press_on_the_game_is_released_over_the_view() {
    let assets = TestAssets::engine();
    let mut player = player(&assets, None);
    press_key(&mut player, Key::F3);
    press_key(&mut player, Key::F3);
    button(&mut player, ON_GAME, true);
    assert!(watcher(&mut player).is_down);
    button(&mut player, ON_BOTH, false);
    let seen = watcher(&mut player);
    assert_eq!((seen.presses, seen.releases), (1, 1));
    assert!(!seen.is_down);

    // Closing the view during a press on it leaves no half of a click to the game.
    button(&mut player, ON_BOTH, true);
    press_key(&mut player, Key::F3);
    button(&mut player, ON_BOTH, false);
    let seen = watcher(&mut player);
    assert_eq!((seen.presses, seen.releases), (1, 1));
}

#[test]
fn a_press_on_the_view_ends_when_the_window_loses_the_focus() {
    let assets = TestAssets::engine();
    let mut player = player(&assets, None);
    press_key(&mut player, Key::F3);
    press_key(&mut player, Key::F3);
    button(&mut player, ON_BOTH, true);
    player.events.push(Event::WindowFocused(false));
    player.frame();
    // The next press on the game is the game's.
    click(&mut player, ON_BUTTON);
    let seen = watcher(&mut player);
    assert_eq!((seen.presses, seen.releases), (1, 1));
    assert_eq!(button_clicks(&mut player), 1);

    // The window may hear of the release after all, which is not the game's.
    button(&mut player, ON_BOTH, true);
    player.events.push(Event::WindowFocused(false));
    player.frame();
    button(&mut player, ON_BUTTON, false);
    let seen = watcher(&mut player);
    assert_eq!((seen.presses, seen.releases), (1, 1));
}

#[test]
fn the_view_shows_a_mouse_cursor_of_its_own() {
    let assets = TestAssets::engine();
    let mut player = player(&assets, None);
    move_to(&mut player, ON_BOTH);
    assert_eq!(player.cursor, CursorIcon::PointingHand, "the button's");
    press_key(&mut player, Key::F3);
    press_key(&mut player, Key::F3);
    assert_eq!(player.cursor, CursorIcon::Default);
}

#[test]
fn a_paused_game_can_be_profiled() {
    let assets = TestAssets::engine();
    let mut player = player(&assets, None);
    player.ok(json!({"cmd": "pause"}));
    press_key(&mut player, Key::F3);
    press_key(&mut player, Key::F3);
    assert!(shows(&player, "Slowest frames"));
    // A click on the thread of this test closes what it did. Tests on other threads can be
    // in the profile too, but none of them has an open view.
    assert!(shows(&player, "Profiler overlay"));
    let thread = "CPU: runtime::player::overlay::tests::a_paused_game";
    let at = text_at(&player, thread).unwrap();
    click(&mut player, at);
    let is_closed = shows(&player, thread) && !shows(&player, "Profiler overlay");
    assert!(is_closed, "{:?}", player.texts);
}

/// The switches as the next frame of the game gets them.
fn switches(player: &Player) -> RenderSwitches {
    player.overlay().switches().clone()
}

#[test]
fn a_click_on_a_switch_changes_how_the_game_renders_until_all_are_reset() {
    let assets = TestAssets::engine();
    let mut player = player(&assets, None);
    let [bloom, fog] = [Uuid::from_u128(1), Uuid::from_u128(2)];
    player.effects = vec![(bloom, "Bloom"), (fog, "Fog Of War")];
    press_key(&mut player, Key::F3);
    assert!(!shows(&player, "Render scale") && !shows(&player, "Switched: "));
    press_key(&mut player, Key::F3);
    assert_eq!(switches(&player), RenderSwitches::default());

    let click_on = |player: &mut Player, name: &str| {
        let at = text_at(player, name).unwrap_or_else(|| panic!("{name}: {:?}", player.texts));
        click(player, at);
    };
    let places = |player: &Player| ["Bloom", "Fog Of War"].map(|name| text_at(player, name));
    let before = places(&player);
    for name in ["50%", "Shadows", "Bloom", "Fog Of War"] {
        click_on(&mut player, name);
    }
    let changed = switches(&player);
    assert_eq!(changed.render_size((1000, 2000)), (500, 1000));
    assert!(!changed.shadows);
    assert_eq!(changed.effects_off, [bloom, fog]);
    assert!(shows(&player, "Switches (changed)"));
    assert_eq!(
        places(&player),
        before,
        "an effect that is off stays in place"
    );
    click_on(&mut player, "Bloom");
    assert_eq!(switches(&player).effects_off, [fog]);

    // Closing the view keeps them, and the compact view says so.
    press_key(&mut player, Key::F3);
    assert_eq!(switches(&player).effects_off, [fog]);
    press_key(&mut player, Key::F3);
    let note = "Switched: render scale 50 percent, shadows off, 1 effect off";
    assert!(shows(&player, note), "{:?}", player.texts);

    press_key(&mut player, Key::F3);
    click_on(&mut player, "Reset all");
    assert_eq!(switches(&player), RenderSwitches::default());
    assert!(!shows(&player, "Switches (changed)"));
}

#[test]
fn a_full_hd_window_shows_scopes_under_the_switches_without_scrolling() {
    let assets = TestAssets::engine();
    let mut player = player(&assets, None);
    // 1920x1080 pixels on a display scaled to 125 percent.
    player.window = vec2(1536.0, 864.0);
    let names = ["Bloom", "Fog", "Outline", "Vignette"].iter().cycle();
    let effects = names
        .enumerate()
        .map(|(id, name)| (Uuid::from_u128(id as u128), *name));
    player.effects = effects.take(8).collect();
    press_key(&mut player, Key::F3);
    press_key(&mut player, Key::F3);
    let bottom = player.window.y - MARGIN;
    // The slowest frames fill their list.
    for _ in 0..12 {
        player.frame();
    }
    std::thread::sleep(Duration::from_millis(300));
    player.frame();
    player.frame();
    let listed = texts(&player);
    let listed = listed
        .iter()
        .filter(|text| text.starts_with("Frame "))
        .count();
    assert_eq!(listed, 1 + 10, "{:?}", player.texts);
    let header = text_at(&player, "Scope").expect("the scopes show");
    assert!(bottom - header.y >= 9.0 * 22.0, "{header:?}");
}
