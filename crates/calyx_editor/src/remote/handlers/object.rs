//! Game objects: creating, instantiating a prefab,
//! reparenting, deleting, moving, and the selection.

use std::path::PathBuf;

use calyx_engine::context::GameContext;
use calyx_engine::remote::{resolve_object, transform_data, RemoteRuntime, ResponseSlot};
use calyx_engine::scene::{GameObject, Scene};
use calyx_remote_protocol::response::{CreateObjectResponse, ObjectPlacement, SelectionResponse};
use calyx_remote_protocol::{ErrorKind, TransformSpace};
use nalgebra::UnitQuaternion;
use nalgebra_glm::Vec3;
use uuid::Uuid;

use super::{respond, CommandResult};
use crate::commands;
use crate::prefab_instances;
use crate::scene_edit::SceneEdit;
use crate::selection::{Selection, SelectionType};
use crate::session::EditorSession;
use crate::EditorAppState;

impl EditorAppState {
    pub(super) fn remote_create_object(
        &mut self,
        name: String,
        parent: Option<String>,
    ) -> CommandResult {
        let scene = self.session.game.scenes.simulation_scene();
        let parent = parent
            .map(|selector| resolve_object(scene, &selector))
            .transpose()?;
        let game_object = commands::create_object(&mut self.session, Some(name), parent);
        let uuid = self
            .session
            .game
            .scenes
            .simulation_scene()
            .uuid(game_object);
        respond(CreateObjectResponse {
            id: uuid.to_string(),
        })
    }

    pub(super) fn remote_instantiate_prefab(
        &mut self,
        path: PathBuf,
        parent: Option<String>,
        position: Option<[f32; 3]>,
        rotation_euler_deg: Option<[f32; 3]>,
        scale: Option<[f32; 3]>,
    ) -> CommandResult {
        let asset_id = self.remote_prefab_asset(path)?;
        self.session.flush_pending_inspector_value_edits();
        let mut edit = SceneEdit::begin("Remote instantiate prefab");
        match instantiate_prefab_under(
            &mut edit,
            &mut self.session.game,
            asset_id,
            parent.as_deref(),
            [position, rotation_euler_deg, scale],
        ) {
            Ok(placement) => {
                self.session.commit_scene_edit(edit);
                respond(placement)
            }
            Err(error) => {
                edit.cancel();
                Err(error)
            }
        }
    }

    pub(super) fn remote_set_transform(
        &mut self,
        object: &str,
        position: Option<[f32; 3]>,
        rotation_euler_deg: Option<[f32; 3]>,
        scale: Option<[f32; 3]>,
        space: TransformSpace,
    ) -> CommandResult {
        let game_object = resolve_object(self.session.game.scenes.simulation_scene(), object)?;
        commands::edit_scene(&mut self.session, "Set transform", |scene| {
            let mut transform = match space {
                TransformSpace::Local => scene.transform(game_object),
                TransformSpace::World => scene.world_transform(game_object),
            };
            apply_transform_parts(&mut transform, [position, rotation_euler_deg, scale]);
            match space {
                TransformSpace::Local => scene.set_transform(game_object, &transform.matrix()),
                TransformSpace::World => scene.set_world_transform(game_object, transform.matrix()),
            }
            respond(transform_data(&transform))
        })
    }

    pub(super) fn remote_get_selection(&self) -> CommandResult {
        let selection = &self.session.selection;
        respond(SelectionResponse {
            selection_type: format!("{:?}", selection.ty()),
            objects: selection.iter().map(|id| id.to_string()).collect(),
        })
    }

    pub(super) fn remote_select(&mut self, objects: Vec<String>) -> CommandResult {
        let scene = self.session.game.scenes.simulation_scene();
        let ids = objects
            .iter()
            .map(|selector| {
                resolve_object(scene, selector).map(|game_object| scene.uuid(game_object))
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.session.selection = Selection::from_iter(SelectionType::GameObject, ids.into_iter());
        Ok(Some(serde_json::Value::Null))
    }
}

/// Deletes the object `object` selects, with its descendants, as the
/// hierarchy does: the objects go at the end of the frame, and the reply waits
/// until then, so the next command sees them gone. A headless editor deletes
/// them at once, since a frame would advance the game.
pub(super) fn remote_delete_object(
    session: &mut EditorSession,
    runtime: &mut RemoteRuntime,
    slot: &ResponseSlot,
    object: &str,
) -> CommandResult {
    let game_object = resolve_object(session.game.scenes.simulation_scene(), object)?;
    commands::delete_object(session, game_object);
    if session.headless {
        commands::flush_deletes(session);
        return Ok(Some(serde_json::Value::Null));
    }
    // The flush runs before `remote_update_end` polls, in the same frame.
    runtime.wait_frames(slot, 1)
}

/// The parts of a transform a command gives: position, rotation as XYZ Euler
/// angles in degrees, and scale, each left as it is when `None`.
type TransformParts = [Option<[f32; 3]>; 3];

/// Overwrites the parts of `transform` that `parts` gives.
fn apply_transform_parts(
    transform: &mut calyx_engine::math::Transform,
    [position, rotation_euler_deg, scale]: TransformParts,
) {
    if let Some([x, y, z]) = position {
        transform.position = Vec3::new(x, y, z);
    }
    if let Some([x, y, z]) = rotation_euler_deg {
        transform.rotation =
            UnitQuaternion::from_euler_angles(x.to_radians(), y.to_radians(), z.to_radians());
    }
    if let Some([x, y, z]) = scale {
        transform.scale = Vec3::new(x, y, z);
    }
}

/// Instantiates the prefab asset `asset_id` through `edit`, linked to the
/// prefab, under the object `parent` selects or at the scene root, then
/// overwrites the parts of the instance root's local transform that `local`
/// gives. Responds with the instance root's [`ObjectPlacement`].
fn instantiate_prefab_under(
    edit: &mut SceneEdit,
    game: &mut GameContext,
    asset_id: Uuid,
    parent: Option<&str>,
    local: TransformParts,
) -> Result<ObjectPlacement, (ErrorKind, String)> {
    let parent = parent
        .map(|selector| resolve_object(game.scenes.simulation_scene(), selector))
        .transpose()?;
    let id = prefab_instances::instantiate_prefab_under(edit, game, asset_id, parent)
        .map_err(|error| (ErrorKind::BadRequest, error))?;
    let scene = edit.scene_mut(game);
    let instance = scene.find(id).ok_or_else(|| {
        (
            ErrorKind::Internal,
            format!("the instance {id} is missing from the scene"),
        )
    })?;
    if local.iter().any(Option::is_some) {
        let mut transform = scene.transform(instance);
        apply_transform_parts(&mut transform, local);
        scene.set_transform(instance, &transform.matrix());
    }
    Ok(object_placement(scene, instance))
}

/// Moves the object `object` selects under the object `parent` selects, or
/// to the scene root, through [`commands::reparent`], and answers with its
/// placement.
pub(super) fn remote_set_parent(
    session: &mut EditorSession,
    object: &str,
    parent: Option<&str>,
) -> CommandResult {
    let scene = session.game.scenes.simulation_scene();
    let game_object = resolve_object(scene, object)?;
    let parent = parent
        .map(|selector| resolve_object(scene, selector))
        .transpose()?;
    commands::reparent(session, game_object, parent, None)
        .map_err(|error| (ErrorKind::BadRequest, error))?;
    respond(object_placement(
        session.game.scenes.simulation_scene(),
        game_object,
    ))
}

/// An object's id, its parent's id (the scene root's at the top level, as
/// `get_object` reports it), and its local and world transforms.
fn object_placement(scene: &Scene, game_object: GameObject) -> ObjectPlacement {
    ObjectPlacement {
        id: scene.uuid(game_object).to_string(),
        parent: scene
            .parent_uuid(game_object)
            .map(|parent| parent.to_string()),
        local_transform: transform_data(&scene.transform(game_object)),
        world_transform: transform_data(&scene.world_transform(game_object)),
    }
}

#[cfg(test)]
mod tests;
