//! The editor's scene commands: every scene operation that both a panel and
//! remote control perform. Each command is one undo step under its own
//! label, and behaves the same whoever calls it.
//!
//! A delete only queues its objects; [`flush_deletes`] removes them at the
//! end of the frame and records the undo step then, so the step holds the
//! removal and comes after every other edit of the frame. The session holds
//! the queue, so nothing else removes the objects before the step is taken.

use std::convert::Infallible;

use calyx_engine::component::ComponentID;
use calyx_engine::context::GameContext;
use calyx_engine::math::Transform;
use calyx_engine::scene::{GameObject, Scene, SiblingDir};
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::scene_edit::SceneEdit;
use crate::selection::{Selection, SelectionType};
use crate::session::EditorSession;

/// The undo label of the deletes flushed in one frame.
const DELETE_LABEL: &str = "Delete game object";

/// Runs `write` on the scene the editor shows as one undo step labelled
/// `label`, recorded when `write` succeeds. Inspector edits still pending
/// are committed first, so they come before this step in the history.
pub(crate) fn edit_scene<T, E>(
    session: &mut EditorSession,
    label: impl Into<String>,
    write: impl FnOnce(&mut Scene) -> Result<T, E>,
) -> Result<T, E> {
    session.flush_pending_inspector_value_edits();
    let mut edit = SceneEdit::begin(label);
    let result = write(edit.scene_mut(&mut session.game));
    match result {
        Ok(_) => session.commit_scene_edit(edit),
        Err(_) => edit.cancel(),
    }
    result
}

/// Creates a game object named `name`, or given the next free name, under
/// `parent` or at the scene root.
pub(crate) fn create_object(
    session: &mut EditorSession,
    name: Option<String>,
    parent: Option<GameObject>,
) -> GameObject {
    let id = name.map(|name| ComponentID {
        name,
        ..Default::default()
    });
    let Ok(game_object) = edit_scene(session, "Create game object", |scene| {
        let game_object = scene.create(id, parent);
        log::info!(
            "Added game object to scene: object={} parent={}",
            object_label(scene, game_object),
            object_label(scene, parent.unwrap_or_else(|| scene.root()))
        );
        Ok::<_, Infallible>(game_object)
    });
    game_object
}

/// Queues `game_object` and its descendants for deletion at the end of the
/// frame, in [`flush_deletes`], and clears the selection if it holds one of
/// them. Returns their ids.
pub(crate) fn delete_object(session: &mut EditorSession, game_object: GameObject) -> Vec<Uuid> {
    let scene = session.game.scenes.simulation_scene_mut();
    let removed: Vec<Uuid> = scene
        .descendants(game_object)
        .map(|object| scene.uuid(object))
        .collect();
    log::info!(
        "Deleted game object: object={}",
        object_label(scene, game_object)
    );
    // Queued in the session, not with `Scene::delete`: the game update's
    // scene prepare flushes the scene's own queue before `flush_deletes`
    // runs, and the removal would then reach no undo step.
    let scene_id = scene.id();
    match &mut session.queued_deletes {
        Some((queued_in, objects)) if *queued_in == scene_id => objects.push(game_object),
        queued => *queued = Some((scene_id, vec![game_object])),
    }
    let selection = &session.selection;
    if selection.is(SelectionType::GameObject)
        && selection.iter().any(|selected| removed.contains(&selected))
    {
        session.selection = Selection::none();
    }
    removed
}

/// Removes the objects [`delete_object`] queued this frame, as one undo
/// step. Runs at the end of every frame, after the panels and the game
/// update, and at once for a delete command in a headless editor.
pub(crate) fn flush_deletes(session: &mut EditorSession) {
    let Some((scene_id, objects)) = session.queued_deletes.take() else {
        return;
    };
    // Objects queued in a scene that has since been replaced, such as the
    // play copy after Stop or one an undo rebuilt, went with it. An undo that
    // only wrote values back keeps the scene, and the delete comes after it.
    if session.game.scenes.simulation_scene().id() != scene_id {
        return;
    }
    let Ok(()) = edit_scene(session, DELETE_LABEL, |scene| {
        for game_object in objects {
            scene.delete(game_object);
        }
        scene.flush_deletes();
        Ok::<_, Infallible>(())
    });
}

/// Moves `game_object`, with its descendants, under `parent` or to the
/// scene root, keeping its world transform. It goes before `sibling` when
/// one is given, else after the new parent's children. Refuses a parent
/// inside the object's own subtree, a parent with zero scale on an axis, and
/// a parent under which the object's world transform would need shear.
pub(crate) fn reparent(
    session: &mut EditorSession,
    game_object: GameObject,
    parent: Option<GameObject>,
    sibling: Option<GameObject>,
) -> Result<(), String> {
    reparent_all(session, &[game_object], parent, sibling)
}

/// Moves each of `objects` as [`reparent`] does, in this order and as one undo step. An
/// object that cannot be moved stays, with a warning. When none can, this fails with the
/// reasons.
pub(crate) fn reparent_all(
    session: &mut EditorSession,
    objects: &[GameObject],
    parent: Option<GameObject>,
    sibling: Option<GameObject>,
) -> Result<(), String> {
    edit_scene(session, "Reparent game object", |scene| {
        // A sibling that moves too stands for the first one after it that stays.
        let target = parent.unwrap_or_else(|| scene.root());
        let mut sibling = sibling;
        while let Some(moved) = sibling.filter(|sibling| objects.contains(sibling)) {
            let next = scene.index_in_parent(target, moved, SiblingDir::After);
            sibling = next.and_then(|index| scene.child_at(target, index));
        }
        let mut refused = Vec::new();
        for object in objects {
            if let Err(reason) = set_parent_keeping_world(scene, *object, parent, sibling) {
                refused.push(reason);
            }
        }
        if !refused.is_empty() && refused.len() == objects.len() {
            return Err(refused.join("; "));
        }
        for reason in refused {
            log::warn!("Left a game object where it was: {reason}");
        }
        Ok(())
    })
}

/// Shows or hides `objects` as one undo step.
pub(crate) fn set_visible(session: &mut EditorSession, objects: &[GameObject], visible: bool) {
    let Ok(()) = edit_scene(session, "Edit scene hierarchy", |scene| {
        for object in objects {
            scene.write_component::<ComponentID, _>(*object, |id| id.visible = visible);
            log::info!(
                "Set game object visibility: object={} visible={visible}",
                object_label(scene, *object)
            );
        }
        Ok::<_, Infallible>(())
    });
}

/// `objects` without those that are inside another one of them.
pub(crate) fn outermost(scene: &Scene, objects: &[GameObject]) -> Vec<GameObject> {
    let is_inside = |object: GameObject| scene.ancestors(object).any(|it| objects.contains(&it));
    let objects = objects.iter().copied();
    objects.filter(|object| !is_inside(*object)).collect()
}

fn set_parent_keeping_world(
    scene: &mut Scene,
    game_object: GameObject,
    parent: Option<GameObject>,
    sibling: Option<GameObject>,
) -> Result<(), String> {
    if let Some(parent) = parent {
        if scene.is_descendant(game_object, parent) {
            let reason = if parent == game_object {
                "itself".to_string()
            } else {
                format!("{:?}, which is inside it", scene.name(parent))
            };
            return Err(format!(
                "cannot parent {:?} under {reason}",
                scene.name(game_object)
            ));
        }
    }
    // A local transform holds no shear, so under a parent with non-uniform
    // scale an object turned off the parent's axes cannot keep its world
    // transform. Check before the hierarchy changes.
    let target = parent.unwrap_or_else(|| scene.root());
    let parent_world = scene.world_transform(target);
    // A parent scaled to zero on an axis has no inverse: everything under it
    // is flattened.
    if parent_world.scale.iter().any(|scale| scale.abs() < 1e-6) {
        return Err(format!(
            "cannot parent {:?} under {:?} keeping its world transform: the parent has \
             zero scale on an axis",
            scene.name(game_object),
            scene.name(target)
        ));
    }
    let world = scene.world_transform(game_object).matrix();
    let local = Transform::from(&(parent_world.inverse_matrix() * world));
    let kept = parent_world.matrix() * local.matrix();
    // Each column, the object's three world axes and its position, is
    // compared against its own length, so neither a long axis nor a distant
    // position can hide a deformation of the others. The position also
    // allows for the rounding of the parent's own position. Written so a
    // non-finite difference is refused too.
    let error = kept - world;
    let parent_distance = parent_world.position.norm();
    let kept_exactly = (0..4).all(|column| {
        let error = error.fixed_view::<3, 1>(0, column).norm();
        let mut length = world.fixed_view::<3, 1>(0, column).norm();
        if column == 3 {
            length = length.max(parent_distance);
        }
        error <= 1e-4 * length + 1e-6
    });
    let finite = local.matrix().iter().all(|value| value.is_finite());
    if !finite || !kept_exactly {
        return Err(format!(
            "cannot parent {:?} under {:?} keeping its world transform: the parent's \
             non-uniform scale would shear it",
            scene.name(game_object),
            scene.name(target)
        ));
    }
    scene
        .set_parent_with_sibling(
            game_object,
            parent,
            sibling.map(|sibling| (sibling, SiblingDir::Before)),
        )
        .map_err(|error| error.to_string())?;
    scene.set_transform(game_object, &local.matrix());
    log::info!(
        "Reparented game object: object={} parent={}",
        object_label(scene, game_object),
        object_label(scene, target)
    );
    Ok(())
}

/// Adds a default component of type `type_uuid` to `game_object`. Refuses
/// [`ComponentID`], which the scene manages, and a component the object
/// already has, since binding it again would reset it.
pub(crate) fn add_component(
    session: &mut EditorSession,
    game_object: GameObject,
    type_uuid: Uuid,
) -> Result<(), String> {
    if type_uuid == ComponentID::type_uuid() {
        return Err("ComponentID is managed by the scene and cannot be added".into());
    }
    let name = component_name(&session.game, type_uuid);
    if has_component(&session.game, game_object, type_uuid) {
        let scene = session.game.scenes.simulation_scene();
        return Err(format!(
            "{} already has component {name}",
            scene.name(game_object)
        ));
    }
    edit_scene(session, format!("Add {name}"), |scene| {
        scene.bind_component_dyn(game_object, type_uuid);
        log::info!(
            "Added component to game object: component={name} type_uuid={type_uuid} object={}",
            object_label(scene, game_object)
        );
        Ok(())
    })
}

/// Removes `game_object`'s component of type `type_uuid`, if it has one.
pub(crate) fn remove_component(
    session: &mut EditorSession,
    game_object: GameObject,
    type_uuid: Uuid,
) {
    let name = component_name(&session.game, type_uuid);
    let Ok(()) = edit_scene(session, format!("Remove {name}"), |scene| {
        if scene.remove_component_dyn(game_object, type_uuid) {
            log::info!(
                "Removed component from game object: component={name} type_uuid={type_uuid} object={}",
                object_label(scene, game_object)
            );
        }
        Ok::<_, Infallible>(())
    });
}

/// Enables or disables `game_object`'s component of type `type_uuid`.
/// Returns whether the object has that component.
pub(crate) fn set_component_enabled(
    session: &mut EditorSession,
    game_object: GameObject,
    type_uuid: Uuid,
    enabled: bool,
) -> bool {
    let name = component_name(&session.game, type_uuid);
    let verb = if enabled { "Enable" } else { "Disable" };
    edit_scene(session, format!("{verb} {name}"), |scene| {
        if !scene.set_component_enabled_dyn(game_object, type_uuid, enabled) {
            return Err(());
        }
        log::info!(
            "Set component enabled: component={name} type_uuid={type_uuid} object={} enabled={enabled}",
            object_label(scene, game_object)
        );
        Ok(())
    })
    .is_ok()
}

fn has_component(game: &GameContext, game_object: GameObject, type_uuid: Uuid) -> bool {
    let registry = game.registries.components();
    registry.component(type_uuid).is_some_and(|prototype| {
        game.scenes
            .simulation_scene()
            .read_component_dyn(game_object, prototype, |_| ())
            .is_some()
    })
}

fn component_name(game: &GameContext, type_uuid: Uuid) -> String {
    game.registries
        .types()
        .display_name(type_uuid)
        .unwrap_or_else(|| type_uuid.to_string())
}

fn object_label(scene: &Scene, game_object: GameObject) -> String {
    format!("{} ({})", scene.name(game_object), scene.uuid(game_object))
}

#[cfg(test)]
pub(crate) mod tests;
