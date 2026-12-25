use super::{write_untracked, SceneEdit, UntrackedScene};
use crate::scene_document::SceneDocument;
use calyx_engine::context::GameContext;
use calyx_engine::test_support::test_game_context;
use std::path::Path;

fn document() -> SceneDocument {
    SceneDocument::new(Path::new("scene-edit-test-project"))
}

fn object_count(game: &GameContext) -> usize {
    game.scenes.current_scene().objects().count()
}

#[test]
fn commit_records_every_write_as_one_undo_step() {
    let mut game = test_game_context();
    let mut document = document();

    let mut edit = SceneEdit::begin("Add objects");
    edit.scene_mut(&mut game).create(None, None);
    edit.scene_mut(&mut game).create(None, None);
    edit.commit(&mut document, &game);
    assert_eq!(object_count(&game), 2);
    assert!(document.is_dirty());

    document.undo(&mut game);
    assert_eq!(object_count(&game), 0);
    assert!(!document.can_undo(&game), "the edit was one step");
    document.redo(&mut game);
    assert_eq!(object_count(&game), 2);
}

#[test]
fn cancel_records_nothing() {
    let mut game = test_game_context();
    let document = document();

    let mut edit = SceneEdit::begin("Add object");
    edit.scene_mut(&mut game).create(None, None);
    edit.cancel();

    assert_eq!(object_count(&game), 1, "the write stays");
    assert!(!document.can_undo(&game));
    assert!(!document.is_dirty());
}

#[test]
fn the_scene_is_captured_at_the_first_write_not_at_begin() {
    let mut game = test_game_context();
    let mut document = document();

    let mut edit = SceneEdit::begin("Add object");
    // A write made after begin but outside the edit is not part of it.
    game.scenes.current_scene_mut().create(None, None);
    edit.scene_mut(&mut game).create(None, None);
    edit.commit(&mut document, &game);

    document.undo(&mut game);
    assert_eq!(object_count(&game), 1, "undo keeps the earlier write");
}

#[test]
fn an_edit_that_writes_nothing_records_nothing() {
    let mut game = test_game_context();
    let mut document = document();

    let mut edit = SceneEdit::begin("Import prefab");
    let objects = game.scenes.simulation_scene().objects().count();
    edit.commit(&mut document, &game);

    assert_eq!(objects, 0);
    assert!(!document.can_undo(&game));
    assert!(!document.is_dirty());
}

#[test]
fn simulation_writes_apply_but_record_nothing() {
    let mut game = test_game_context();
    let mut document = document();
    game.scenes.start_simulation();

    let mut edit = SceneEdit::begin("Add object");
    edit.scene_mut(&mut game).create(None, None);
    assert_eq!(game.scenes.simulation_scene().objects().count(), 1);
    // Stopping before the commit must not record the simulation's write
    // against the authoring scene either.
    game.scenes.stop_simulation();
    edit.commit(&mut document, &game);

    assert_eq!(object_count(&game), 0);
    assert!(!document.can_undo(&game));
    assert!(!document.is_dirty());
}

#[test]
fn an_untracked_write_changes_the_scene_and_records_nothing() {
    let mut game = test_game_context();
    let document = document();

    write_untracked(&mut game, UntrackedScene::Shown, |scene| {
        scene.create(None, None);
    });

    assert_eq!(object_count(&game), 1);
    assert!(!document.can_undo(&game));
}

#[test]
fn an_untracked_write_reaches_the_authoring_scene_during_simulation() {
    let mut game = test_game_context();
    game.scenes.start_simulation();

    write_untracked(&mut game, UntrackedScene::Authoring, |scene| {
        scene.create(None, None);
    });
    write_untracked(&mut game, UntrackedScene::Shown, |scene| {
        scene.create(None, None);
        scene.create(None, None);
    });

    assert_eq!(object_count(&game), 1, "the authoring scene got one object");
    assert_eq!(game.scenes.simulation_scene().objects().count(), 2);
}
