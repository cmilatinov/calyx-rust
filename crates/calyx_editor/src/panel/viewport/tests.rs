use super::{
    gizmos_id, has_pointer, GizmoDrag, PanelViewport, ALL_GIZMOS, AXES, FIELD_OF_VIEW, FLY_KEYS,
    GIZMOS, GIZMO_LIST, MOVE, PARTICLES, ROTATE, SCALE, SHOWN, SNAP,
};
use crate::panel::Panel;
use crate::scene_document::SceneDocument;
use crate::scene_edit::SceneEdit;
use crate::selection::SelectionType;
use crate::ui::test_screen::{empty_project, rect, texts, texts_in, TestScreen};
use crate::EditorAppState;
use calyx_engine::assets::AssetRef;
use calyx_engine::component::ComponentMesh;
use calyx_engine::context::GameContext;
use calyx_engine::render::{GBufferView, GizmoCategories, GizmoCategory};
use calyx_engine::test_support::{test_game_context, test_registries_with_assets, TestAssets};
use calyx_engine::ui::UiKey;
use egui::{pos2, vec2, Event, Pos2, Rect, Sense};
use nalgebra_glm::{translation, vec3, Mat4};
use std::path::{Path, PathBuf};
use transform_gizmo_egui::{GizmoMode, GizmoOrientation};
use uuid::Uuid;

fn document() -> SceneDocument {
    SceneDocument::new(Path::new("gizmo-drag-test-project"))
}

/// A scratch asset root a scene can be saved into, removed on drop.
struct AssetRoot(PathBuf);

impl AssetRoot {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("gizmo-drag-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).expect("asset root should be created");
        Self(dunce::canonicalize(&root).expect("asset root should canonicalize"))
    }

    fn scene_file(&self) -> PathBuf {
        self.0.join("scene.cxscene")
    }
}

impl Drop for AssetRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn game_with_object() -> (GameContext, Uuid, Mat4) {
    with_object(test_game_context())
}

/// A game whose assets come from `root`, so its scene can be saved there.
fn game_with_object_in(root: &AssetRoot) -> (GameContext, Uuid, Mat4) {
    with_object(GameContext::new(test_registries_with_assets(vec![root
        .0
        .clone()])))
}

fn with_object(mut game: GameContext) -> (GameContext, Uuid, Mat4) {
    let scene = game.scenes.current_scene_mut();
    let object = scene.create(None, None);
    let start = translation(&vec3(1.0, 2.0, 3.0));
    scene.set_transform(object, &start);
    let id = scene.uuid(object);
    (game, id, start)
}

fn local_matrix(game: &GameContext, id: Uuid) -> Mat4 {
    let scene = game.scenes.simulation_scene();
    scene.transform(scene.find(id).unwrap()).matrix()
}

fn drag(game: &mut GameContext, id: Uuid) -> GizmoDrag {
    drag_in(&document(), game, id)
}

fn drag_in(document: &SceneDocument, game: &mut GameContext, id: Uuid) -> GizmoDrag {
    let object = game.scenes.simulation_scene().find(id).unwrap();
    let mut drag = GizmoDrag::begin(document, game, object);
    drag.move_to(game, translation(&vec3(5.0, 0.0, 0.0)));
    drag.move_to(game, translation(&vec3(9.0, 0.0, 0.0)));
    drag
}

#[test]
fn a_finished_gizmo_drag_is_one_undo_step() {
    let (mut game, id, start) = game_with_object();
    let mut document = SceneDocument::new(Path::new("gizmo-drag-test-project"));

    drag(&mut game, id).commit(&mut document, &game);
    assert_eq!(local_matrix(&game, id), translation(&vec3(9.0, 0.0, 0.0)));
    assert!(document.is_dirty());

    document.undo(&mut game);
    assert_eq!(local_matrix(&game, id), start);
}

#[test]
fn an_abandoned_gizmo_drag_restores_the_transform() {
    let root = AssetRoot::new();
    let (mut game, id, start) = game_with_object_in(&root);
    let mut document = document();
    document
        .save(&mut game, root.scene_file())
        .expect("the scene saves");

    drag_in(&document, &mut game, id).abandon(&mut document, &mut game);

    assert_eq!(local_matrix(&game, id), start, "the drag is rolled back");
    assert!(!document.can_undo(&game));
    assert!(!document.is_dirty());
}

#[test]
fn an_abandoned_simulation_drag_restores_the_simulation_transform() {
    let (mut game, id, start) = game_with_object();
    game.scenes.start_simulation();

    drag(&mut game, id).abandon(&mut document(), &mut game);

    assert_eq!(local_matrix(&game, id), start);
}

#[test]
fn an_abandoned_drag_restores_the_authoring_scene_after_simulation_starts() {
    let (mut game, id, start) = game_with_object();
    let drag = drag(&mut game, id);
    game.scenes.start_simulation();

    drag.abandon(&mut document(), &mut game);

    let scene = game.scenes.current_scene();
    assert_eq!(scene.transform(scene.find(id).unwrap()).matrix(), start);
}

#[test]
fn an_abandoned_drag_keeps_a_transform_written_after_it() {
    // Such as an undo made while the viewport was hidden mid-drag.
    let (mut game, id, _) = game_with_object();
    let drag = drag(&mut game, id);
    let elsewhere = translation(&vec3(0.0, 4.0, 0.0));
    let scene = game.scenes.current_scene_mut();
    let object = scene.find(id).unwrap();
    scene.set_transform(object, &elsewhere);

    drag.abandon(&mut document(), &mut game);

    assert_eq!(local_matrix(&game, id), elsewhere);
}

#[test]
fn an_abandoned_drag_keeps_a_transform_saved_during_it() {
    let root = AssetRoot::new();
    let (mut game, id, _) = game_with_object_in(&root);
    let mut document = document();
    let drag = drag_in(&document, &mut game, id);
    // Saved while the viewport was hidden, with the drag's transform.
    document
        .save(&mut game, root.scene_file())
        .expect("the scene saves");

    drag.abandon(&mut document, &mut game);

    assert_eq!(local_matrix(&game, id), translation(&vec3(9.0, 0.0, 0.0)));
    assert!(!document.is_dirty(), "the scene matches the file");
}

#[test]
fn an_abandoned_drag_keeps_a_transform_an_edit_recorded_during_it() {
    // Such as a remote command, which captures the whole scene.
    let (mut game, id, _) = game_with_object();
    let mut document = document();
    let drag = drag_in(&document, &mut game, id);
    let mut edit = SceneEdit::begin("Create object");
    edit.scene_mut(&mut game).create(None, None);
    edit.commit(&mut document, &game);

    drag.abandon(&mut document, &mut game);
    let moved = translation(&vec3(9.0, 0.0, 0.0));
    assert_eq!(local_matrix(&game, id), moved);

    // Undoing and redoing the edit agree with the scene.
    document.undo(&mut game);
    assert_eq!(local_matrix(&game, id), moved);
    document.redo(&mut game);
    assert_eq!(local_matrix(&game, id), moved);
}

#[test]
fn changing_the_selection_mid_drag_abandons_the_drag() {
    let (mut game, a, start) = game_with_object();
    let b = {
        let scene = game.scenes.current_scene_mut();
        let object = scene.create(None, None);
        scene.uuid(object)
    };
    let mut document = document();
    let mut viewport = PanelViewport::default();
    viewport.transform_edit = Some(drag_in(&document, &mut game, a));

    viewport.end_mismatched_drag(&mut document, &mut game, Some(a));
    assert!(
        viewport.transform_edit.is_some(),
        "same object: keeps going"
    );

    viewport.end_mismatched_drag(&mut document, &mut game, Some(b));
    assert!(viewport.transform_edit.is_none());
    assert!(viewport.drag_suspended, "the gizmo waits for the release");
    assert_eq!(local_matrix(&game, a), start);
    assert!(!document.can_undo(&game));
}

#[test]
fn an_abandoned_drag_of_a_removed_object_does_nothing() {
    let (mut game, id, _) = game_with_object();
    let drag = drag(&mut game, id);
    let scene = game.scenes.current_scene_mut();
    let object = scene.find(id).unwrap();
    scene.delete(object);
    scene.flush_deletes();

    drag.abandon(&mut document(), &mut game);

    assert!(game.scenes.current_scene().find(id).is_none());
}

#[test]
fn viewport_pass_continuity_rejects_inactive_tab_gaps() {
    assert!(PanelViewport::viewport_pass_is_continuous(Some(8), 9));
    assert!(PanelViewport::viewport_pass_is_continuous(Some(8), 8));
    assert!(!PanelViewport::viewport_pass_is_continuous(Some(8), 10));
}

#[test]
fn transform_shortcuts_require_viewport_focus() {
    assert!(PanelViewport::transform_shortcuts_enabled(true, false));
    assert!(!PanelViewport::transform_shortcuts_enabled(false, false));
    assert!(!PanelViewport::transform_shortcuts_enabled(true, true));
}

#[test]
fn the_toolbar_changes_what_the_view_shows() {
    let (_project, mut state) = empty_project();
    let (mut screen, mut panel) = (TestScreen::new(500.0, 400.0), PanelViewport::default());

    let mut pick = |state: &mut _, key| {
        screen.click(&mut panel, state, SHOWN);
        screen.show(&mut panel, state);
        screen.key(&mut panel, state, key);
        screen.key(&mut panel, state, UiKey::Enter);
    };
    pick(&mut *state, UiKey::ArrowDown);
    assert_eq!(state.view.gbuffer_view, Some(GBufferView::Albedo));
    pick(&mut *state, UiKey::ArrowUp);
    assert_eq!(state.view.gbuffer_view, None);

    screen.click(&mut panel, &mut state, PARTICLES);
    assert!(!state.view.preview_particles);
    screen.click(&mut panel, &mut state, PARTICLES);
    assert!(state.view.preview_particles);

    screen.type_into(&mut panel, &mut state, FIELD_OF_VIEW, "90");
    screen.key(&mut panel, &mut state, UiKey::Enter);
    let degrees = state.view.camera.camera.fov_x.to_degrees();
    assert!((degrees - 90.0).abs() < 0.01, "{degrees}");
}

#[test]
fn the_gizmo_list_stays_open_while_categories_are_chosen() {
    let (_project, mut state) = empty_project();
    let (mut screen, mut panel) = (TestScreen::new(500.0, 400.0), PanelViewport::default());
    let shown = |screen: &mut TestScreen, panel: &mut _, state: &mut _| {
        let frame = screen.show(panel, state);
        let list = rect(&frame, GIZMO_LIST).is_some();
        (texts_in(&frame, GIZMOS)[1].to_owned(), list)
    };
    let list = |text: &str| (text.to_owned(), true);
    assert_eq!(
        shown(&mut screen, &mut panel, &mut state),
        ("All".into(), false)
    );

    screen.click(&mut panel, &mut state, GIZMOS);
    assert_eq!(shown(&mut screen, &mut panel, &mut state), list("All"));
    for category in [GizmoCategory::Colliders, GizmoCategory::Navigation] {
        screen.click(&mut panel, &mut state, &gizmos_id(category));
        assert!(!state.view.gizmos.contains(category));
    }
    assert!(state.view.gizmos.contains(GizmoCategory::Lights));
    assert_eq!(shown(&mut screen, &mut panel, &mut state), list("4 of 6"));

    screen.click(&mut panel, &mut state, ALL_GIZMOS);
    assert_eq!(state.view.gizmos, GizmoCategories::ALL);
    screen.click(&mut panel, &mut state, ALL_GIZMOS);
    assert_eq!(state.view.gizmos, GizmoCategories::NONE);
    assert_eq!(shown(&mut screen, &mut panel, &mut state), list("None"));

    screen.key(&mut panel, &mut state, UiKey::Escape);
    screen.show(&mut panel, &mut state);
    assert!(!panel.choosing_gizmos);
}

#[test]
fn the_toolbar_changes_the_handle() {
    let (_project, mut state) = empty_project();
    let (mut screen, mut panel) = (TestScreen::new(600.0, 400.0), PanelViewport::default());
    for (button, modes) in [
        (ROTATE, GizmoMode::all_rotate()),
        (SCALE, GizmoMode::all_scale()),
        (MOVE, GizmoMode::all_translate()),
    ] {
        screen.click(&mut panel, &mut state, button);
        assert_eq!(state.view.gizmo_modes, modes, "{button}");
    }
    for (name, orientation) in [
        ("Local", GizmoOrientation::Local),
        ("World", GizmoOrientation::Global),
    ] {
        screen.click(&mut panel, &mut state, AXES);
        assert!(state.view.gizmo_orientation == orientation, "{name}");
        let frame = screen.show(&mut panel, &mut state);
        assert_eq!(texts_in(&frame, AXES), [name]);
    }
    screen.click(&mut panel, &mut state, SNAP);
    assert!(state.view.snaps);
    screen.click(&mut panel, &mut state, SNAP);
    assert!(!state.view.snaps);
}

#[test]
fn a_narrow_toolbar_shows_every_control() {
    let (_project, mut state) = empty_project();
    let width = 260.0;
    let (mut screen, mut panel) = (TestScreen::new(width, 400.0), PanelViewport::default());
    let frame = screen.show(&mut panel, &mut state);
    for control in [
        MOVE,
        ROTATE,
        SCALE,
        AXES,
        SNAP,
        PARTICLES,
        GIZMOS,
        SHOWN,
        FIELD_OF_VIEW,
    ] {
        let place = rect(&frame, control).unwrap();
        assert!(
            place.min.x >= 0.0 && place.max.x <= width,
            "{control}: {place:?}"
        );
    }
}

#[test]
fn a_field_of_view_out_of_range_stays_until_it_is_edited() {
    let (_project, mut state) = empty_project();
    let (mut screen, mut panel) = (TestScreen::new(500.0, 400.0), PanelViewport::default());
    let narrow = 12.4_f32.to_radians();
    state.view.camera.camera.fov_x = narrow;

    screen.click(&mut panel, &mut state, FIELD_OF_VIEW);
    screen.key(&mut panel, &mut state, UiKey::Enter);
    assert_eq!(state.view.camera.camera.fov_x, narrow);
    for (typed, limit) in [("5", 30.0), ("500", 160.0)] {
        screen.type_into(&mut panel, &mut state, FIELD_OF_VIEW, typed);
        screen.key(&mut panel, &mut state, UiKey::Enter);
        let degrees = state.view.camera.camera.fov_x.to_degrees();
        assert!((degrees - limit).abs() < 0.01, "{degrees}");
    }
}

#[test]
fn a_drag_from_elsewhere_does_not_reach_the_view() {
    let ctx = egui::Context::default();
    let window = Rect::from_min_size(egui::Pos2::ZERO, vec2(200.0, 100.0));
    let (tab, view) = window.split_left_right_at_fraction(0.5);
    let frame = |events: Vec<Event>| {
        let raw = egui::RawInput {
            screen_rect: Some(window),
            events,
            ..Default::default()
        };
        let mut on_view = false;
        let _ = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.interact(tab, ui.id().with("tab"), Sense::click_and_drag());
                let view = ui.interact(view, ui.id().with("view"), Sense::click_and_drag());
                on_view = has_pointer(&view);
            });
        });
        on_view
    };
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let (on_tab, on_view) = (pos2(50.0, 50.0), pos2(150.0, 50.0));
    frame(vec![Event::PointerMoved(on_view)]);
    assert!(frame(Vec::new()));
    assert!(frame(vec![button(on_view, true)]));
    assert!(frame(vec![button(on_view, false)]));

    frame(vec![Event::PointerMoved(on_tab)]);
    frame(vec![button(on_tab, true)]);
    frame(vec![Event::PointerMoved(on_view)]);
    assert!(!frame(Vec::new()));
    frame(vec![button(on_view, false)]);
    assert!(frame(Vec::new()));
}

/// The view on a cube at the origin, which the camera looks at.
struct ViewTest {
    ctx: egui::Context,
    panel: PanelViewport,
    state: Box<EditorAppState>,
    cube: Uuid,
    /// Whether the window is in front of others.
    is_in_front: bool,
    _assets: TestAssets,
}

const MIDDLE: Pos2 = pos2(200.0, 150.0);

impl ViewTest {
    fn new() -> Self {
        let (assets, mut state) = empty_project();
        // Without a window the camera takes no input.
        state.session.headless = false;
        let game = &mut state.session.game;
        let asset = |name| game.registries.assets().asset_id(name).unwrap();
        let mesh = ComponentMesh {
            mesh: AssetRef::from_id(asset("engine/meshes/cube")),
            material: AssetRef::from_id(asset("engine/materials/default")),
            ..Default::default()
        };
        let scene = game.scenes.current_scene_mut();
        let cube = scene.create(None, None);
        scene.add_component(cube, mesh);
        let cube = scene.uuid(cube);
        let mut test = Self {
            ctx: egui::Context::default(),
            panel: PanelViewport::default(),
            state,
            cube,
            is_in_front: true,
            _assets: assets,
        };
        test.point_at(MIDDLE);
        test
    }

    fn frame(&mut self, events: Vec<Event>) {
        let window = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0));
        let raw = egui::RawInput {
            screen_rect: Some(window),
            events,
            focused: self.is_in_front,
            ..Default::default()
        };
        let (panel, state) = (&mut self.panel, &mut self.state);
        let _ = self.ctx.run(raw, |ctx| {
            state.begin_frame(ctx);
            let builder = egui::UiBuilder::new().max_rect(window);
            let mut ui = egui::Ui::new(ctx.clone(), "panel".into(), builder);
            panel.show_view(&mut ui, state);
            let simulated = state.update_game(ctx);
            state.end_frame(simulated);
        });
    }

    /// Moves the pointer and waits until the view has rendered with it there.
    fn point_at(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        for _ in 0..4 {
            self.frame(Vec::new());
        }
    }

    fn button(&mut self, at: Pos2, button: egui::PointerButton, pressed: bool) {
        self.frame(vec![Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }]);
    }

    fn click(&mut self, at: Pos2) {
        self.button(at, egui::PointerButton::Primary, true);
        self.button(at, egui::PointerButton::Primary, false);
    }

    fn key(&mut self, key: egui::Key, pressed: bool) {
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
    }

    /// Whether the view says how far the gizmo has moved the object.
    fn shows_gizmo_status(&mut self) -> bool {
        self.shows("dX: ")
    }

    fn shows(&mut self, start: &str) -> bool {
        let mut screen = TestScreen::new(400.0, 300.0);
        let frame = screen.show(&mut self.panel, &mut self.state);
        texts(&frame).iter().any(|text| text.starts_with(start))
    }

    fn is_selected(&self) -> bool {
        let selection = &self.state.session.selection;
        selection.contains(SelectionType::GameObject, self.cube)
    }
}

#[test]
fn the_object_under_the_pointer_is_outlined_and_a_click_selects_it() {
    let mut test = ViewTest::new();
    assert_eq!(test.state.view.hovered_game_object, Some(test.cube));
    test.point_at(pos2(5.0, 5.0));
    assert_eq!(test.state.view.hovered_game_object, None);
    test.click(pos2(5.0, 5.0));
    assert!(!test.is_selected());
    test.point_at(MIDDLE);
    test.click(MIDDLE);
    assert!(test.is_selected());
}

#[test]
fn a_drag_of_the_gizmo_moves_the_selected_object_in_one_undo_step() {
    let mut test = ViewTest::new();
    test.click(MIDDLE);
    test.point_at(MIDDLE);
    let before = local_matrix(&test.state.session.game, test.cube);
    let primary = egui::PointerButton::Primary;
    test.button(MIDDLE, primary, true);
    for step in 1..=4 {
        test.frame(vec![Event::PointerMoved(
            MIDDLE + vec2(step as f32 * 10.0, 0.0),
        )]);
    }
    let moved = local_matrix(&test.state.session.game, test.cube);
    assert!((moved - before).norm() > 0.1, "{moved}");
    assert!(test.shows_gizmo_status());
    test.button(MIDDLE + vec2(40.0, 0.0), primary, false);
    assert!(!test.shows_gizmo_status());
    let session = &mut test.state.session;
    assert!(session.document.can_undo(&session.game));
    assert!(test.is_selected());
}

#[test]
fn the_keys_choose_the_gizmo_of_a_view_that_was_clicked() {
    let mut test = ViewTest::new();
    test.key(egui::Key::E, true);
    assert_eq!(test.state.view.gizmo_modes, GizmoMode::all_translate());
    test.key(egui::Key::E, false);
    test.click(MIDDLE);
    // The remote control sends keys to a window behind others.
    test.is_in_front = false;
    for (key, modes) in [
        (egui::Key::E, GizmoMode::all_rotate()),
        (egui::Key::R, GizmoMode::all_scale()),
        (egui::Key::Q, GizmoMode::all_translate()),
    ] {
        test.key(key, true);
        assert_eq!(test.state.view.gizmo_modes, modes, "{key:?}");
        test.key(key, false);
    }
    let before = test.state.view.gizmo_orientation;
    test.key(egui::Key::Z, true);
    assert!(test.state.view.gizmo_orientation != before);
}

#[test]
fn a_drag_with_the_secondary_button_turns_and_flies_the_camera() {
    let mut test = ViewTest::new();
    let camera = |test: &ViewTest| test.state.view.camera.transform.matrix();
    let before = camera(&test);
    test.key(egui::Key::W, true);
    test.frame(Vec::new());
    assert_eq!(camera(&test), before, "keys alone do not move it");
    assert!(!test.shows(FLY_KEYS));

    let secondary = egui::PointerButton::Secondary;
    test.button(MIDDLE, secondary, true);
    for step in 1..=4 {
        test.frame(vec![Event::PointerMoved(
            MIDDLE + vec2(step as f32 * 10.0, 0.0),
        )]);
    }
    let after = camera(&test);
    assert!((after.column(2) - before.column(2)).norm() > 0.001, "turns");
    assert!((after.column(3) - before.column(3)).norm() > 0.001, "flies");
    assert!(test.shows(FLY_KEYS));
    test.button(MIDDLE, secondary, false);
    assert!(!test.shows(FLY_KEYS));
}
