use super::*;
use crate::commands::tests::{find, house_and_roof, test_session};
use crate::remote::runtime::tests::test_runtime;
use calyx_engine::component::ComponentID;

/// "Lid" child, removed on drop.
struct PrefabRoot(std::path::PathBuf);

impl PrefabRoot {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("calyx-remote-prefab-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("asset root should be created");
        let root = Self(dunce::canonicalize(&dir).expect("asset root should canonicalize"));
        let mut authoring = calyx_engine::test_support::test_game_context();
        let scene = authoring.scenes.current_scene_mut();
        let body = named(scene, "Crate", None);
        named(scene, "Lid", Some(body));
        scene.set_transform(body, &nalgebra_glm::translation(&Vec3::new(0.0, 0.0, 7.0)));
        let prefab = scene.create_prefab(body);
        crate::scene_file::write_prefab_file(&root.prefab_file(), &prefab)
            .expect("prefab should be written");
        root
    }

    fn prefab_file(&self) -> std::path::PathBuf {
        self.0.join("crate.cxprefab")
    }

    /// A game whose assets include the prefab, and the prefab's asset id.
    fn game(&self) -> (GameContext, Uuid) {
        let game = GameContext::new(calyx_engine::test_support::test_registries_with_assets(
            vec![self.0.clone()],
        ));
        let asset_id = game
            .registries
            .assets()
            .asset_id_from_path(&self.prefab_file())
            .expect("prefab should be registered");
        (game, asset_id)
    }
}

impl Drop for PrefabRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn named(scene: &mut Scene, name: &str, parent: Option<GameObject>) -> GameObject {
    let id = ComponentID {
        name: name.into(),
        ..Default::default()
    };
    scene.create(Some(id), parent)
}

fn document() -> crate::scene_document::SceneDocument {
    crate::scene_document::SceneDocument::new(std::path::Path::new("remote-test-project"))
}

fn near(actual: Vec3, expected: [f32; 3]) -> bool {
    (actual - Vec3::new(expected[0], expected[1], expected[2])).norm() < 1e-4
}

#[test]
fn a_prefab_instantiates_under_a_parent_at_a_local_transform() {
    let root = PrefabRoot::new();
    let (mut game, asset_id) = root.game();
    let mut document = document();
    let house = named(game.scenes.current_scene_mut(), "House", None);
    game.scenes.current_scene_mut().set_transform(
        house,
        &nalgebra_glm::translation(&Vec3::new(10.0, 0.0, 0.0)),
    );

    let mut edit = SceneEdit::begin("Remote instantiate prefab");
    let data = instantiate_prefab_under(
        &mut edit,
        &mut game,
        asset_id,
        Some("House"),
        [
            Some([1.0, 0.0, 0.0]),
            Some([0.0, 90.0, 0.0]),
            Some([2.0, 2.0, 2.0]),
        ],
    )
    .expect("the prefab should instantiate");
    edit.commit(&mut document, &game);

    let scene = game.scenes.current_scene();
    let id: Uuid = data.id.parse().unwrap();
    let instance = scene.find(id).expect("the instance exists");
    assert_eq!(scene.name(instance), "Crate");
    assert_eq!(scene.parent(instance), Some(house));
    let local = scene.transform(instance);
    assert!(near(local.position, [1.0, 0.0, 0.0]), "{local:?}");
    assert!(near(local.scale, [2.0, 2.0, 2.0]), "{local:?}");
    // 90 degrees about y turns +x into -z.
    assert!(
        near(local.rotation * Vec3::x(), [0.0, 0.0, -1.0]),
        "{local:?}"
    );
    assert!(near(
        scene.world_transform(instance).position,
        [11.0, 0.0, 0.0]
    ));
    assert!(
        scene
            .children(instance)
            .any(|child| scene.name(child) == "Lid"),
        "the instance holds the prefab's objects"
    );

    // The instance is one undo step.
    document.undo(&mut game);
    assert!(game.scenes.current_scene().find(id).is_none());
}

#[test]
fn a_prefab_keeps_its_root_transform_where_none_is_given() {
    let root = PrefabRoot::new();
    let (mut game, asset_id) = root.game();
    let mut edit = SceneEdit::begin("Remote instantiate prefab");
    let data = instantiate_prefab_under(
        &mut edit,
        &mut game,
        asset_id,
        None,
        [None, None, Some([3.0, 3.0, 3.0])],
    )
    .expect("the prefab should instantiate");
    edit.cancel();

    let scene = game.scenes.current_scene();
    let instance = scene.find(data.id.parse().unwrap()).unwrap();
    assert_eq!(
        scene.parent(instance),
        Some(scene.root()),
        "at the scene root"
    );
    let local = scene.transform(instance);
    assert!(near(local.position, [0.0, 0.0, 7.0]), "{local:?}");
    assert!(near(local.scale, [3.0, 3.0, 3.0]), "{local:?}");
}

#[test]
fn a_prefab_under_an_unknown_parent_instantiates_nothing() {
    let root = PrefabRoot::new();
    let (mut game, asset_id) = root.game();
    let before = game.scenes.current_scene().objects().count();
    let mut edit = SceneEdit::begin("Remote instantiate prefab");
    let (kind, message) =
        instantiate_prefab_under(&mut edit, &mut game, asset_id, Some("Nowhere"), [None; 3])
            .expect_err("an unknown parent is refused");
    edit.cancel();

    assert_eq!(kind, ErrorKind::NotFound);
    assert!(message.contains("Nowhere"), "{message}");
    assert_eq!(game.scenes.current_scene().objects().count(), before);
}

#[test]
fn a_remote_delete_answers_after_the_end_of_frame_flush() {
    let mut session = test_session(calyx_engine::test_support::test_game_context());
    let mut runtime = test_runtime();
    let slot = ResponseSlot {
        client: 1,
        request_id: 7,
    };
    let scene = session.game.scenes.current_scene_mut();
    let house = named(scene, "House", None);
    named(scene, "Roof", Some(house));

    let result = remote_delete_object(&mut session, &mut runtime, &slot, "House");

    assert_eq!(result, Ok(None), "the reply waits for the flush");
    assert!(
        find(&session, "House").is_some(),
        "the house stays until the flush"
    );
    assert_eq!(runtime.pending.len(), 1);

    // The end of the frame, in the order `EditorApp::update` runs it.
    commands::flush_deletes(&mut session);
    runtime.frame_index += 1;
    let render_context = session.game.registries.render_context().clone();
    runtime.poll_pending(&render_context, false);

    assert!(runtime.pending.is_empty(), "the reply has gone");
    assert!(find(&session, "House").is_none());
    assert!(find(&session, "Roof").is_none());
    session.undo_scene_edit();
    assert!(
        find(&session, "House").is_some(),
        "the delete is one undo step"
    );
    assert!(find(&session, "Roof").is_some());
}

#[test]
fn a_remote_delete_of_an_unknown_object_is_not_found() {
    let mut session = test_session(calyx_engine::test_support::test_game_context());
    let mut runtime = test_runtime();
    let slot = ResponseSlot {
        client: 1,
        request_id: 7,
    };
    let (kind, _) = remote_delete_object(&mut session, &mut runtime, &slot, "Nowhere")
        .expect_err("an unknown selector is refused");
    assert_eq!(kind, ErrorKind::NotFound);
    assert!(runtime.pending.is_empty());
}

#[test]
fn a_remote_reparent_keeps_the_world_transform() {
    let mut session = test_session(calyx_engine::test_support::test_game_context());
    let (house, roof) = house_and_roof(&mut session);

    let data = remote_set_parent(&mut session, "Roof", Some("House"))
        .expect("the roof should move under the house")
        .expect("the reply is immediate");

    let scene = session.game.scenes.current_scene();
    assert_eq!(scene.parent(roof), Some(house));
    assert!(near(scene.world_transform(roof).position, [0.0, 5.0, 0.0]));
    assert_eq!(data["parent"], scene.uuid(house).to_string());
    assert!(session.can_undo_scene_edit(), "the move is one undo step");
}

#[test]
fn a_remote_reparent_under_a_descendant_is_a_bad_request() {
    let mut session = test_session(calyx_engine::test_support::test_game_context());
    let (house, roof) = house_and_roof(&mut session);
    session
        .game
        .scenes
        .current_scene_mut()
        .set_parent(roof, Some(house))
        .unwrap();

    let (kind, message) =
        remote_set_parent(&mut session, "House", Some("Roof")).expect_err("a cycle is refused");

    assert_eq!(kind, ErrorKind::BadRequest);
    assert!(message.contains("\"Roof\""), "{message}");
    assert!(!session.can_undo_scene_edit());
}

#[test]
fn a_remote_reparent_of_an_unknown_object_or_parent_is_not_found() {
    let mut session = test_session(calyx_engine::test_support::test_game_context());
    house_and_roof(&mut session);
    for (object, parent) in [("Nowhere", Some("House")), ("Roof", Some("Nowhere"))] {
        let (kind, message) = remote_set_parent(&mut session, object, parent)
            .expect_err("an unknown selector is refused");
        assert_eq!(kind, ErrorKind::NotFound);
        assert!(message.contains("Nowhere"), "{message}");
    }
}
