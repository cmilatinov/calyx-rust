use std::fs;
use std::time::{Duration, Instant};

use calyx_engine::component::ComponentID;
use calyx_engine::scene::Prefab;
use calyx_engine::test_support::{test_game_context, TestAssets};
use calyx_engine::ui::FocusRequest;

use super::*;
use crate::app_state::tests::test_state;
use crate::file_dialog::FileDialog;
use crate::panel::PanelId;
use crate::reflect_ui::assets::shader_inspector::ShaderInspector;
use crate::scene_file::write_prefab_file;
use crate::ui::test_screen::{rect, texts_in, TestScreen, WithTools};

#[test]
fn file_name_str_returns_last_component() {
    assert_eq!(
        file_name_str(Path::new("assets/props/crate.cxprefab")),
        Some("crate.cxprefab")
    );
    assert_eq!(file_name_str(Path::new("assets/props")), Some("props"));
}

#[test]
fn file_name_str_is_none_without_a_file_name() {
    assert_eq!(file_name_str(Path::new("")), None);
    assert_eq!(file_name_str(Path::new("assets/..")), None);
}

#[test]
fn file_name_str_is_none_for_non_utf8_names() {
    #[cfg(unix)]
    let name = {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        OsStr::from_bytes(b"\xff.png").to_owned()
    };
    #[cfg(windows)]
    let name = {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        OsString::from_wide(&[0xD800, 0x0061])
    };
    assert_eq!(file_name_str(Path::new(&name)), None);
}

#[test]
fn the_name_of_the_open_folder_stays_visible_in_a_narrow_panel() {
    let long = "a_folder_with_a_long_name";
    let longer = "a_much_longer_name_than_a_narrow_panel_has_space_for_in_its_path";
    let mut it = Fixture::with(|root| {
        fs::create_dir_all(root.join("props").join(long).join("inner")).unwrap();
        fs::create_dir_all(root.join(longer)).unwrap();
    });
    let root = it.browser.root.clone();

    it.browser.folder = root.join("props").join(long).join("inner");
    it.screen = TestScreen::new(1200.0, 400.0);
    let wide = it.screen.show(&mut it.browser, &mut it.state);
    let whole = rect(&wide, OPEN_FOLDER).unwrap().width();
    let crumb = format!("{CRUMB}props/{long}");
    assert!(rect(&wide, &crumb).unwrap().max.x < rect(&wide, OPEN_FOLDER).unwrap().min.x);

    it.screen = TestScreen::new(300.0, 400.0);
    let narrow = it.screen.show(&mut it.browser, &mut it.state);
    let name = rect(&narrow, OPEN_FOLDER).unwrap();
    assert_eq!(name.width(), whole);
    let next = rect(&narrow, SIZE).unwrap();
    assert!(name.max.x <= next.min.x, "{name:?}");
    assert!(
        rect(&narrow, &crumb).unwrap().max.x > name.min.x,
        "the path should be too long for the panel"
    );
    it.click(CRUMB);
    assert_eq!(it.folder(), "", "the first folder can still be clicked");

    // A name that is too long by itself is cut before the slider.
    it.browser.folder = root.join(longer);
    let narrow = it.screen.show(&mut it.browser, &mut it.state);
    let name = rect(&narrow, OPEN_FOLDER).unwrap();
    assert!(name.width() > whole && name.max.x <= next.min.x, "{name:?}");
}

/// The browser over an asset folder with the folders "props" and "props/old", and files.
struct Fixture {
    /// Keeps the files until the test ends.
    _assets: TestAssets,
    state: Box<EditorAppState>,
    screen: TestScreen,
    browser: AssetBrowser,
}

impl Fixture {
    fn new() -> Self {
        Self::with(|_| {})
    }

    /// The same, with the files that `add` writes to the root.
    fn with(add: impl FnOnce(&Path)) -> Self {
        let mut assets = TestAssets::engine();
        let old = assets.added_path("project/props/old/crate_old.cxanim");
        let root = dunce::canonicalize(old.ancestors().nth(3).unwrap()).unwrap();
        for file in [
            "Banner.cxanim",
            "arena.cxanim",
            "props/crate.cxanim",
            "props/old/crate_old.cxanim",
            "props/notes.txt",
        ] {
            fs::write(root.join(file), "{}").unwrap();
        }
        add(&root);
        let state = test_state(&root, true);
        Self {
            _assets: assets,
            state,
            screen: TestScreen::new(700.0, 400.0),
            browser: AssetBrowser::new(root),
        }
    }

    fn click(&mut self, id: &str) {
        self.screen.click(&mut self.browser, &mut self.state, id);
    }

    fn create(&mut self) {
        let browser = std::mem::replace(&mut self.browser, AssetBrowser::new(PathBuf::new()));
        let mut panel = PanelContentBrowser { browser };
        self.screen
            .click(&mut WithTools(&mut panel), &mut self.state, CREATE);
        self.browser = panel.browser;
    }

    /// Picks an item of the menu of a file.
    fn pick(&mut self, file: &str, item: &str) {
        let tile = format!("{TILE}{file}");
        self.screen
            .right_click(&mut self.browser, &mut self.state, &tile);
        self.click(item);
    }

    /// Whether an animation graph was opened since the last call.
    fn opened_graph(&mut self) -> bool {
        self.state.session.take_focus_request() == Some(PanelId::Animator)
    }

    fn objects(&self) -> Vec<String> {
        let scene = self.state.session.game.scenes.simulation_scene();
        scene.objects().map(|object| scene.name(object)).collect()
    }

    fn double_click(&mut self, id: &str) {
        self.screen
            .double_click(&mut self.browser, &mut self.state, id);
    }

    fn key(&mut self, key: UiKey) {
        self.screen.key(&mut self.browser, &mut self.state, key);
    }

    fn names(&mut self) -> Vec<String> {
        self.screen.show(&mut self.browser, &mut self.state);
        let entries = self.browser.entries.iter();
        entries.map(|entry| entry.name().to_owned()).collect()
    }

    fn folder(&self) -> String {
        id_of("", &self.browser.root, &self.browser.folder)
    }

    fn selected_asset(&self) -> Option<PathBuf> {
        let id = self.state.session.selection.first(SelectionType::Asset)?;
        let registry = self.state.session.game.registries.assets();
        registry.asset_meta_from_id(id)?.path
    }
}

#[test]
fn folders_come_first_and_open_with_a_double_click_the_path_and_the_tree() {
    let mut it = Fixture::new();
    assert_eq!(it.names(), ["props", "arena.cxanim", "Banner.cxanim"]);
    let frame = it.screen.show(&mut it.browser, &mut it.state);
    assert_eq!(
        texts_in(&frame, &format!("{TILE}arena.cxanim")),
        ["arena", "Animation graph"]
    );

    it.click("assets/tile/props");
    assert_eq!(it.folder(), "", "one click only selects");
    it.double_click("assets/tile/props");
    assert_eq!(it.names(), ["old", "crate.cxanim", "notes.txt"]);
    it.double_click("assets/tile/props/old");
    assert_eq!(it.folder(), "props/old");
    it.click("assets/path/props");
    assert_eq!(it.folder(), "props");
    it.click(CRUMB);
    assert_eq!(it.folder(), "");

    // The tree shows the folders that were opened.
    it.click("assets/folder/props/old");
    assert_eq!(it.folder(), "props/old");
    it.click("assets/arrow/props");
    let frame = it.screen.show(&mut it.browser, &mut it.state);
    assert!(rect(&frame, "assets/folder/props/old").is_none());
    it.click("assets/folder/props");
    it.click("assets/folder/props");
    assert_eq!(it.folder(), "", "a click on the open folder goes back");
}

#[test]
fn a_search_finds_the_assets_under_the_open_folder() {
    let mut it = Fixture::new();
    it.screen
        .type_into(&mut it.browser, &mut it.state, SEARCH, "CRATE");
    assert_eq!(it.names(), ["crate_old.cxanim", "crate.cxanim"]);
    it.click("assets/tile/props/crate.cxanim");
    assert!(it.selected_asset().unwrap().ends_with("props/crate.cxanim"));
    assert!(!it.opened_graph(), "one click only selects");
    it.double_click("assets/tile/props/crate.cxanim");
    assert!(it.opened_graph());

    it.click(&format!("{SEARCH}/clear"));
    it.double_click("assets/tile/props");
    it.screen
        .type_into(&mut it.browser, &mut it.state, SEARCH, "a");
    assert_eq!(
        it.names(),
        ["crate_old.cxanim", "crate.cxanim"],
        "the files above are not found"
    );
}

#[test]
fn enter_opens_what_is_selected() {
    let mut it = Fixture::new();
    it.click("assets/tile/props");
    it.key(UiKey::Enter);
    assert_eq!(it.folder(), "props");
    it.click("assets/tile/props/crate.cxanim");
    it.key(UiKey::Space);
    assert_eq!(it.folder(), "props");
    assert!(it.selected_asset().unwrap().ends_with("crate.cxanim"));
    assert!(!it.opened_graph());
    it.key(UiKey::Enter);
    assert!(it.opened_graph());
    it.click("assets/tile/props/old");
    assert_eq!(it.selected_asset(), None);
    it.key(UiKey::Enter);
    assert_eq!(it.folder(), "props/old");
}

#[test]
fn a_gamepad_selects_with_the_first_press_and_opens_with_the_next() {
    let mut it = Fixture::new();
    it.click("assets/tile/props");
    let mut press = |button| {
        let held = Held::default();
        it.screen
            .press(&mut it.browser, &mut it.state, button, held);
        (it.selected_asset().is_some(), it.opened_graph())
    };
    press(GamepadButton::DPadRight);
    assert_eq!(press(GamepadButton::South), (true, false));
    assert_eq!(press(GamepadButton::South), (true, true));
}

#[test]
fn the_menus_create_and_open_assets() {
    let mut it = Fixture::new();
    it.create();
    it.click(NEW_ANIMATION_GRAPH);
    assert!(it.browser.root.join("untitled.cxanim").is_file());
    it.double_click("assets/tile/props");
    it.screen.right_click(&mut it.browser, &mut it.state, SPACE);
    it.click(NEW_POST_PROCESS_PROFILE);
    let created = fs::read_dir(it.browser.root.join("props")).unwrap();
    let is_profile = |path: PathBuf| path.extension().is_some_and(|it| it == "cxpostfx");
    assert!(created.flatten().any(|file| is_profile(file.path())));

    it.screen.right_click(
        &mut it.browser,
        &mut it.state,
        "assets/tile/props/crate.cxanim",
    );
    assert!(it.selected_asset().unwrap().ends_with("crate.cxanim"));
    let frame = it.screen.show(&mut it.browser, &mut it.state);
    assert!(rect(&frame, OPEN).is_some());
    it.click(OPEN);
    assert!(it.opened_graph());
    let frame = it.screen.show(&mut it.browser, &mut it.state);
    assert!(rect(&frame, OPEN).is_none(), "the menu closed");
}

#[test]
fn a_new_animation_graph_replaces_no_other_one() {
    let mut it = Fixture::new();
    let file = |it: &Fixture, name: &str| it.browser.root.join(name);
    it.create();
    it.click(NEW_ANIMATION_GRAPH);
    fs::write(file(&it, "untitled.cxanim"), "mine").unwrap();
    it.create();
    it.click(NEW_ANIMATION_GRAPH);
    let first = fs::read_to_string(file(&it, "untitled.cxanim")).unwrap();
    assert_eq!(first, "mine");
    assert!(file(&it, "untitled_1.cxanim").is_file());
}

#[test]
fn the_menu_of_a_prefab_imports_it_and_updates_its_instances() {
    // A prefab before and after it got a "Lid".
    let mut authoring = test_game_context();
    let scene = authoring.scenes.current_scene_mut();
    let named = |name: &str| ComponentID {
        name: name.into(),
        ..Default::default()
    };
    let object = scene.create(Some(named("Box")), None);
    let before: Prefab = scene.create_prefab(object);
    scene.create(Some(named("Lid")), Some(object));
    let after = scene.create_prefab(object);

    let file = "box.cxprefab";
    let mut it = Fixture::with(|root| write_prefab_file(&root.join(file), &before).unwrap());
    it.pick(file, "assets/menu/extra/1");
    assert!(it.objects().is_empty(), "nothing to update yet");
    it.key(UiKey::Escape);
    it.pick(file, "assets/menu/extra/0");
    assert_eq!(it.objects(), ["Box"]);
    write_prefab_file(&it.browser.root.join(file), &after).unwrap();
    it.pick(file, "assets/menu/extra/1");
    assert_eq!(it.objects(), ["Box", "Lid"]);
    it.state.session.undo_scene_edit();
    assert_eq!(it.objects(), ["Box"]);
    it.state.session.undo_scene_edit();
    assert!(it.objects().is_empty());
}

#[test]
fn the_menu_of_a_shader_creates_a_material() {
    fn material() -> PathBuf {
        std::env::temp_dir().join(format!("calyx-made-{}.cxmat", std::process::id()))
    }
    let mut it = Fixture::with(|root| {
        let engine = TestAssets::engine();
        let shader = engine.engine_root().join("engine/shaders/mesh/pbr.wgsl");
        fs::copy(shader, root.join("clay.wgsl")).unwrap();
    });
    it.state.pick_file = |_, _| Box::pin(std::future::ready(Some(material())));
    it.pick("clay.wgsl", "assets/menu/extra/0");
    let Some((FileDialog::SaveMaterial(shader), file)) = it.state.picked_file() else {
        panic!("the menu asks for a file");
    };
    ShaderInspector::create_material(&mut it.state.session, shader, &file);
    let deadline = Instant::now() + Duration::from_secs(30);
    let written = || fs::read_to_string(material()).is_ok_and(|text| text.ends_with('}'));
    while !written() {
        assert!(Instant::now() < deadline, "no material was written");
        std::thread::sleep(Duration::from_millis(10));
    }
    fs::remove_file(material()).unwrap();
}

#[test]
fn the_slider_changes_the_thumbnail_size() {
    let mut it = Fixture::new();
    it.click(SIZE);
    let middle = 0.5 * (THUMBNAIL_MIN_SIZE + THUMBNAIL_MAX_SIZE) as f32;
    assert!((it.browser.size - middle).abs() <= 2.0);
}

#[test]
fn the_thumbnail_size_follows_the_wheel_with_ctrl() {
    let mut it = Fixture::new();
    let tile = "assets/tile/arena.cxanim";
    let width = |it: &mut Fixture| {
        let frame = it.screen.show(&mut it.browser, &mut it.state);
        rect(&frame, tile).unwrap().height()
    };
    let before = width(&mut it);
    let held = Held {
        adds: true,
        zoom: 2.0,
        ..Default::default()
    };
    // Over another panel it is not for the thumbnails.
    for (x, larger) in [(-10.0, 0.0), (10.0, theme::THUMBNAIL)] {
        let input = UiInput {
            pointer_position: Some(UiPoint::new(x, 10.0)),
            ..Default::default()
        };
        it.screen.frame(&mut it.browser, &mut it.state, input, held);
        assert_eq!(width(&mut it), before + larger);
    }
    let held = Held { zoom: 0.01, ..held };
    let input = UiInput {
        pointer_position: Some(UiPoint::new(10.0, 10.0)),
        ..Default::default()
    };
    it.screen.frame(&mut it.browser, &mut it.state, input, held);
    assert_eq!(it.browser.size, THUMBNAIL_MIN_SIZE as f32);
}

#[test]
fn enter_after_a_press_in_another_panel_opens_nothing() {
    let mut it = Fixture::new();
    it.click("assets/tile/props");
    for pointer_down in [true, false] {
        let input = UiInput {
            pointer_position: Some(UiPoint::new(-10.0, 10.0)),
            pointer_down,
            focus_request: Some(FocusRequest::Clear),
            ..Default::default()
        };
        let held = Held::default();
        it.screen.frame(&mut it.browser, &mut it.state, input, held);
    }
    it.key(UiKey::Enter);
    assert_eq!(it.folder(), "");
}

#[test]
fn a_thumbnail_without_a_texture_has_a_placeholder() {
    let mut it = Fixture::new();
    let frame = it.screen.show(&mut it.browser, &mut it.state);
    let tile = rect(&frame, "assets/tile/arena.cxanim").unwrap();
    let icons = frame.paint_commands.iter().filter(|command| {
        matches!(command, calyx_engine::ui::PaintCommand::Image { rect, texture, .. }
            if tile.contains(rect.center()) && !texture.starts_with(THUMBNAIL))
    });
    assert_eq!(icons.count(), 1);
}
