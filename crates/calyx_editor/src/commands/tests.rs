use std::path::{Path, PathBuf};

use calyx_engine::component::{ComponentCamera, ComponentID, ComponentPointLight};
use calyx_engine::context::{GameContext, UpdatedScene};
use calyx_engine::math::Transform;
use calyx_engine::scene::{GameObject, Scene};
use calyx_engine::test_support::test_game_context;
use calyx_engine::utils::TypeUuid;
use calyx_project::Project;
use nalgebra::UnitQuaternion;
use nalgebra_glm::Vec3;

use super::*;
use crate::background::Background;
use crate::scene_document::SceneDocument;
use crate::ProjectManager;

const PROJECT: &str = "commands-test-project";

/// A session on `game`'s scene, with no file and an empty undo history.
pub(crate) fn test_session(game: GameContext) -> EditorSession {
    let background = Background::new();
    let project = Project::from_manifest(
        PROJECT,
        "name = \"commands-test\"\ncreation_date = \"2026-01-01T00:00:00Z\"",
    )
    .expect("the project file should parse");
    let project =
        ProjectManager::loaded_for_tests(game.registries.clone(), project, background.clone());
    EditorSession::new(
        game,
        SceneDocument::new(Path::new(PROJECT)),
        PathBuf::from(PROJECT),
        background,
        project,
    )
}

fn named(scene: &mut Scene, name: &str, parent: Option<GameObject>) -> GameObject {
    let id = ComponentID {
        name: name.into(),
        ..Default::default()
    };
    scene.create(Some(id), parent)
}

pub(crate) fn find(session: &EditorSession, name: &str) -> Option<GameObject> {
    let scene = session.game.scenes.current_scene();
    scene.objects().find(|object| scene.name(*object) == name)
}

fn near(actual: Vec3, expected: [f32; 3]) -> bool {
    (actual - Vec3::new(expected[0], expected[1], expected[2])).norm() < 1e-4
}

/// A "House" at x = 10 turned 90 degrees about y, and a "Roof" at the
/// scene root at (0, 5, 0).
pub(crate) fn house_and_roof(session: &mut EditorSession) -> (GameObject, GameObject) {
    let scene = session.game.scenes.current_scene_mut();
    let house = named(scene, "House", None);
    let transform = Transform {
        position: Vec3::new(10.0, 0.0, 0.0),
        rotation: UnitQuaternion::from_euler_angles(0.0, 90f32.to_radians(), 0.0),
        ..Default::default()
    };
    scene.set_transform(house, &transform.matrix());
    let roof = named(scene, "Roof", None);
    scene.set_transform(roof, &nalgebra_glm::translation(&Vec3::new(0.0, 5.0, 0.0)));
    (house, roof)
}

#[test]
fn a_delete_waits_for_the_end_of_the_frame_and_is_one_undo_step() {
    let mut session = test_session(test_game_context());
    let scene = session.game.scenes.current_scene_mut();
    let house = named(scene, "House", None);
    let roof = named(scene, "Roof", Some(house));
    let ids = [scene.uuid(house), scene.uuid(roof)];
    session.selection = Selection::from_id(SelectionType::GameObject, ids[1]);

    let removed = delete_object(&mut session, house);

    assert_eq!(removed, ids);
    let scene = session.game.scenes.current_scene();
    assert!(
        ids.iter().all(|id| scene.find(*id).is_some()),
        "the objects stay until the end of the frame"
    );
    assert!(
        session.selection.iter().next().is_none(),
        "the deleted roof was selected"
    );
    assert!(!session.can_undo_scene_edit(), "nothing is recorded yet");

    flush_deletes(&mut session);

    let scene = session.game.scenes.current_scene();
    assert!(ids.iter().all(|id| scene.find(*id).is_none()));
    assert!(session.is_scene_dirty());
    session.undo_scene_edit();
    assert!(
        find(&session, "House").is_some(),
        "undo brings the house back"
    );
    assert!(find(&session, "Roof").is_some(), "and the roof under it");
    assert!(!session.can_undo_scene_edit(), "the delete was one step");
}

/// The delete's undo step is taken when the objects go, so it comes after
/// the edits made earlier in the frame, and undoing it keeps them.
#[test]
fn a_delete_is_recorded_after_the_other_edits_of_its_frame() {
    let mut session = test_session(test_game_context());
    let (house, _) = house_and_roof(&mut session);

    delete_object(&mut session, house);
    let roof = find(&session, "Roof").unwrap();
    reparent(&mut session, roof, None, None).expect("the roof stays at the root");
    add_component(&mut session, roof, ComponentPointLight::type_uuid())
        .expect("the roof takes a light");
    flush_deletes(&mut session);

    session.undo_scene_edit();
    assert!(
        find(&session, "House").is_some(),
        "undo brings the house back"
    );
    let roof = find(&session, "Roof").unwrap();
    assert!(
        has::<ComponentPointLight>(&session, roof),
        "the light added before the flush stays"
    );
}

/// The editor's frame prepares the scene in its game update, between the
/// panels that queue a delete and [`flush_deletes`]. The prepare must not
/// remove the queued objects, or the delete records no undo step and undo
/// reverts the edit before it instead.
#[test]
fn undo_and_redo_of_a_delete_survive_the_frames_game_update() {
    let mut session = test_session(test_game_context());
    let parent = create_object(&mut session, Some("Parent".into()), None);
    let child = create_object(&mut session, Some("Child".into()), Some(parent));
    edit_scene(&mut session, "Set component", |scene| {
        scene.set_transform(child, &nalgebra_glm::translation(&Vec3::new(1.0, 2.0, 3.0)));
        Ok::<_, Infallible>(())
    })
    .unwrap();

    delete_object(&mut session, parent);
    session.game.prepare_scene(UpdatedScene::Editor {
        preview_particles: false,
    });
    flush_deletes(&mut session);
    assert!(find(&session, "Child").is_none(), "the delete removed it");

    session.undo_scene_edit();
    let child = find(&session, "Child").expect("undo brings the child back");
    let position = session
        .game
        .scenes
        .current_scene()
        .transform(child)
        .position;
    assert!(
        near(position, [1.0, 2.0, 3.0]),
        "undo keeps the position set before the delete: {position:?}"
    );

    session.redo_scene_edit();
    assert!(find(&session, "Child").is_none(), "redo deletes it again");
    assert!(find(&session, "Parent").is_none());
}

#[test]
fn a_frame_without_a_delete_records_nothing() {
    let mut session = test_session(test_game_context());
    house_and_roof(&mut session);
    flush_deletes(&mut session);
    assert!(!session.can_undo_scene_edit());
}

#[test]
fn reparenting_keeps_the_world_transform_as_one_undo_step() {
    let mut session = test_session(test_game_context());
    let (house, roof) = house_and_roof(&mut session);

    reparent(&mut session, roof, Some(house), None).expect("the roof should move under the house");

    let scene = session.game.scenes.current_scene();
    assert_eq!(scene.parent(roof), Some(house));
    assert!(near(scene.world_transform(roof).position, [0.0, 5.0, 0.0]));
    // (-10, 5, 0) from the house, which is turned 90 degrees about y, is
    // (0, 5, -10) in the house's frame.
    assert!(
        near(scene.transform(roof).position, [0.0, 5.0, -10.0]),
        "{:?}",
        scene.transform(roof)
    );

    session.undo_scene_edit();
    let roof = find(&session, "Roof").unwrap();
    let scene = session.game.scenes.current_scene();
    assert_eq!(
        scene.parent(roof),
        Some(scene.root()),
        "undo puts the roof back at the root"
    );
    assert!(near(scene.transform(roof).position, [0.0, 5.0, 0.0]));
}

/// The hierarchy drops an object before a sibling; the world transform is
/// kept there too.
#[test]
fn reparenting_before_a_sibling_keeps_the_world_transform() {
    let mut session = test_session(test_game_context());
    let (house, roof) = house_and_roof(&mut session);
    let door = named(session.game.scenes.current_scene_mut(), "Door", Some(house));

    reparent(&mut session, roof, Some(house), Some(door)).expect("the roof should move");

    let scene = session.game.scenes.current_scene();
    let children: Vec<_> = scene.children_ordered(house).collect();
    assert_eq!(children, [roof, door], "the roof goes before the door");
    assert!(near(scene.world_transform(roof).position, [0.0, 5.0, 0.0]));
}

#[test]
fn reparenting_to_the_root_keeps_the_world_transform() {
    let mut session = test_session(test_game_context());
    let (house, _) = house_and_roof(&mut session);
    let scene = session.game.scenes.current_scene_mut();
    let chimney = named(scene, "Chimney", Some(house));
    scene.set_transform(
        chimney,
        &nalgebra_glm::translation(&Vec3::new(1.0, 2.0, 0.0)),
    );
    // The house turns the chimney's local +x into world -z.
    let world = scene.world_transform(chimney).position;
    assert!(near(world, [10.0, 2.0, -1.0]), "{world:?}");

    reparent(&mut session, chimney, None, None).expect("the chimney should move to the root");

    let scene = session.game.scenes.current_scene();
    assert_eq!(scene.parent(chimney), Some(scene.root()));
    assert!(near(scene.transform(chimney).position, [10.0, 2.0, -1.0]));
}

#[test]
fn reparenting_under_itself_or_a_descendant_is_refused() {
    let mut session = test_session(test_game_context());
    let (house, roof) = house_and_roof(&mut session);
    session
        .game
        .scenes
        .current_scene_mut()
        .set_parent(roof, Some(house))
        .unwrap();

    for (parent, name) in [(roof, "Roof"), (house, "House")] {
        let message =
            reparent(&mut session, house, Some(parent), None).expect_err("a cycle is refused");
        assert!(
            message.contains("\"House\"") && message.contains(&format!("\"{name}\"")),
            "{message}"
        );
    }
    let scene = session.game.scenes.current_scene();
    assert_eq!(scene.parent(house), Some(scene.root()));
    assert_eq!(scene.parent(roof), Some(house));
    assert!(
        !session.can_undo_scene_edit(),
        "a refused move records nothing"
    );
}

/// Under a parent with non-uniform scale, an object turned off the
/// parent's axes would need shear, which a local transform cannot hold.
#[test]
fn reparenting_that_would_shear_the_object_is_refused() {
    let mut session = test_session(test_game_context());
    let scene = session.game.scenes.current_scene_mut();
    let stretched = named(scene, "Stretched", None);
    scene.set_transform(stretched, &nalgebra_glm::scaling(&Vec3::new(2.0, 1.0, 1.0)));
    let turn = |degrees: f32| Transform {
        rotation: UnitQuaternion::from_euler_angles(0.0, 0.0, degrees.to_radians()),
        ..Default::default()
    };
    let tilted = named(scene, "Tilted", None);
    scene.set_transform(tilted, &turn(45.0).matrix());
    let square = named(scene, "Square", None);
    scene.set_transform(square, &turn(90.0).matrix());
    // Far from the origin, the translation must not hide the shear.
    let far = named(scene, "Far", None);
    let far_transform = Transform {
        position: Vec3::new(10000.0, 0.0, 0.0),
        ..turn(45.0)
    };
    scene.set_transform(far, &far_transform.matrix());
    // A long axis must not hide the shear of the short ones either.
    let long = named(scene, "Long", None);
    let long_transform = Transform {
        scale: Vec3::new(1.0, 1.0, 10000.0),
        ..turn(45.0)
    };
    scene.set_transform(long, &long_transform.matrix());

    for (object, name) in [(tilted, "Tilted"), (far, "Far"), (long, "Long")] {
        let message = reparent(&mut session, object, Some(stretched), None)
            .expect_err("a sheared object is refused");
        assert!(
            message.contains(&format!("\"{name}\"")) && message.contains("\"Stretched\""),
            "{message}"
        );
    }
    let scene = session.game.scenes.current_scene();
    for object in [tilted, far, long] {
        assert_eq!(scene.parent(object), Some(scene.root()));
    }
    assert!(
        !session.can_undo_scene_edit(),
        "a refused move records nothing"
    );

    // A turn that stays on the parent's axes needs no shear.
    reparent(&mut session, square, Some(stretched), None)
        .expect("an object on the parent's axes moves");
    let scene = session.game.scenes.current_scene();
    assert_eq!(scene.parent(square), Some(stretched));
    let world = scene.world_transform(square);
    assert!(
        near(world.rotation * Vec3::x(), [0.0, 1.0, 0.0]),
        "{world:?}"
    );
    assert!(near(world.scale, [1.0, 1.0, 1.0]), "{world:?}");
}

/// A parent scaled to zero on an axis flattens anything under it, so no
/// local transform can keep the object's world transform.
#[test]
fn reparenting_under_a_zero_scale_parent_is_refused() {
    let mut session = test_session(test_game_context());
    let (_, roof) = house_and_roof(&mut session);
    let scene = session.game.scenes.current_scene_mut();
    let flat = named(scene, "Flat", None);
    scene.set_transform(flat, &nalgebra_glm::scaling(&Vec3::new(1.0, 0.0, 1.0)));

    let message =
        reparent(&mut session, roof, Some(flat), None).expect_err("a zero-scale parent is refused");
    assert!(message.contains("zero scale"), "{message}");
    let scene = session.game.scenes.current_scene();
    assert_eq!(scene.parent(roof), Some(scene.root()));
    assert!(near(scene.transform(roof).position, [0.0, 5.0, 0.0]));
    assert!(
        !session.can_undo_scene_edit(),
        "a refused move records nothing"
    );
}

/// Rounding grows with the parent's distance from the origin, so an
/// object near the origin still moves under a distant parent.
#[test]
fn reparenting_under_a_distant_parent_keeps_the_world_transform() {
    let mut session = test_session(test_game_context());
    let scene = session.game.scenes.current_scene_mut();
    let distant = named(scene, "Distant", None);
    let transform = Transform {
        position: Vec3::new(123456.7, -98765.4, 54321.1),
        rotation: UnitQuaternion::from_euler_angles(0.3, 1.1, -0.7),
        ..Default::default()
    };
    scene.set_transform(distant, &transform.matrix());
    let pebble = named(scene, "Pebble", None);

    reparent(&mut session, pebble, Some(distant), None)
        .expect("the pebble should move under the distant parent");

    let scene = session.game.scenes.current_scene();
    assert_eq!(scene.parent(pebble), Some(distant));
    let world = scene.world_transform(pebble).position;
    assert!(world.norm() < 0.05, "{world:?}");
}

#[test]
fn a_created_object_is_one_undo_step() {
    let mut session = test_session(test_game_context());
    let (house, _) = house_and_roof(&mut session);

    let door = create_object(&mut session, Some("Door".into()), Some(house));

    let scene = session.game.scenes.current_scene();
    assert_eq!(scene.name(door), "Door");
    assert_eq!(scene.parent(door), Some(house));
    session.undo_scene_edit();
    assert!(find(&session, "Door").is_none());
}

/// An object with a camera, added outside the undo history.
fn object_with_camera(game: &mut GameContext) -> GameObject {
    let scene = game.scenes.current_scene_mut();
    let object = scene.create(None, None);
    scene.add_component(object, ComponentCamera::default());
    object
}

fn has<T: calyx_engine::component::Component>(session: &EditorSession, object: GameObject) -> bool {
    session
        .game
        .scenes
        .simulation_scene()
        .read_component::<T, _, _>(object, |_| ())
        .is_some()
}

fn with_camera(session: &EditorSession) -> GameObject {
    let scene = session.game.scenes.current_scene();
    scene
        .objects()
        .find(|&object| has::<ComponentCamera>(session, object))
        .expect("an object keeps its camera")
}

#[test]
fn adding_and_removing_a_component_are_each_one_undo_step() {
    let mut game = test_game_context();
    let object = object_with_camera(&mut game);
    let mut session = test_session(game);

    add_component(&mut session, object, ComponentPointLight::type_uuid())
        .expect("the light is added");
    remove_component(&mut session, object, ComponentCamera::type_uuid());
    assert!(has::<ComponentPointLight>(&session, object));
    assert!(!has::<ComponentCamera>(&session, object));

    session.undo_scene_edit();
    let object = with_camera(&session);
    assert!(
        has::<ComponentPointLight>(&session, object),
        "undoing the removal keeps the light"
    );
    session.undo_scene_edit();
    let object = with_camera(&session);
    assert!(!has::<ComponentPointLight>(&session, object));
    assert!(!session.can_undo_scene_edit());
}

#[test]
fn adding_a_component_the_object_has_is_refused() {
    let mut game = test_game_context();
    let object = object_with_camera(&mut game);
    let mut session = test_session(game);

    for type_uuid in [ComponentCamera::type_uuid(), ComponentID::type_uuid()] {
        add_component(&mut session, object, type_uuid).expect_err("the add is refused");
    }
    assert!(!session.can_undo_scene_edit());
}

#[test]
fn a_toggle_is_one_undo_step() {
    let mut game = test_game_context();
    let object = object_with_camera(&mut game);
    let mut session = test_session(game);
    let camera_enabled = |session: &EditorSession| {
        let object = with_camera(session);
        session
            .game
            .scenes
            .current_scene()
            .is_component_enabled::<ComponentCamera>(object)
    };

    assert!(set_component_enabled(
        &mut session,
        object,
        ComponentCamera::type_uuid(),
        false
    ));
    assert!(!camera_enabled(&session));
    assert!(session.is_scene_dirty());

    session.undo_scene_edit();
    assert!(camera_enabled(&session), "undo enables the camera again");
    assert!(!session.can_undo_scene_edit(), "the toggle was one step");
    session.redo_scene_edit();
    assert!(!camera_enabled(&session), "redo disables it again");

    let missing = ComponentPointLight::type_uuid();
    assert!(!set_component_enabled(&mut session, object, missing, false));
}

#[test]
fn removing_a_component_the_object_keeps_records_nothing() {
    let mut game = test_game_context();
    let object = object_with_camera(&mut game);
    let mut session = test_session(game);

    // An object keeps its ComponentID, so this removal changes nothing.
    remove_component(&mut session, object, ComponentID::type_uuid());

    assert!(!session.can_undo_scene_edit());
    assert!(!session.is_scene_dirty());
}

#[test]
fn simulation_changes_are_not_recorded() {
    let mut game = test_game_context();
    object_with_camera(&mut game);
    let mut session = test_session(game);
    session.game.scenes.start_simulation();
    let scene = session.game.scenes.simulation_scene();
    let object = scene
        .objects()
        .find(|&object| has::<ComponentCamera>(&session, object))
        .expect("the simulation copies the object");

    add_component(&mut session, object, ComponentPointLight::type_uuid())
        .expect("the light is added to the simulation");
    delete_object(&mut session, object);
    flush_deletes(&mut session);
    session.game.scenes.stop_simulation();

    assert!(!session.can_undo_scene_edit());
}
