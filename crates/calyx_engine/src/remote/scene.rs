//! Reading a scene's objects and components for a remote client, the same for
//! every host.

use calyx_remote_protocol::response::{
    GetObjectResponse, ListObjectsResponse, ObjectSummary, PrefabLinkData, TransformData,
};
use calyx_remote_protocol::ErrorKind;
use uuid::Uuid;

use super::runtime::{respond, CommandError, CommandResult};
use crate::component::ComponentTypeRegistry;
use crate::math::Transform;
use crate::reflect::type_registry::TypeRegistry;
use crate::reflect::TypeInfo;
use crate::registries::Registries;
use crate::scene::{GameObject, Scene};

/// Answers `list_objects` with every object of `scene`.
pub fn list_objects(scene: &Scene, registries: &Registries) -> CommandResult {
    let components = registries.components();
    let types = registries.types();
    let objects = scene
        .objects()
        .map(|game_object| ObjectSummary {
            id: scene.uuid(game_object).to_string(),
            name: scene.name(game_object),
            parent: scene
                .parent(game_object)
                .map(|parent| scene.uuid(parent).to_string()),
            components: object_component_names(scene, &components, &types, game_object),
        })
        .collect();
    respond(ListObjectsResponse { objects })
}

/// Answers `get_object` with the object `selector` selects.
pub fn get_object(scene: &Scene, registries: &Registries, selector: &str) -> CommandResult {
    let game_object = resolve_object(scene, selector)?;
    let components = registries.components();
    let types = registries.types();
    respond(GetObjectResponse {
        id: scene.uuid(game_object).to_string(),
        name: scene.name(game_object),
        parent: scene
            .parent(game_object)
            .map(|parent| scene.uuid(parent).to_string()),
        local_transform: transform_data(&scene.transform(game_object)),
        world_transform: transform_data(&scene.world_transform(game_object)),
        components: object_component_names(scene, &components, &types, game_object),
        disabled_components: disabled_component_names(scene, &components, &types, game_object),
        prefab_link: scene.prefab_link(game_object).map(|link| PrefabLinkData {
            prefab: link.prefab.to_string(),
            object: link.object.to_string(),
        }),
    })
}

/// Answers `get_component` with the serialized `component` of `object`.
pub fn get_component(
    scene: &Scene,
    registries: &Registries,
    object: &str,
    component: &str,
) -> CommandResult {
    let type_uuid = resolve_component_type(registries, component)?;
    let game_object = resolve_object(scene, object)?;
    let registry = registries.components();
    let prototype = registry.component(type_uuid).ok_or_else(|| {
        (
            ErrorKind::NotFound,
            format!("unknown component {type_uuid}"),
        )
    })?;
    let serialized = scene
        .read_component_dyn(game_object, prototype, |instance| instance.serialize())
        .ok_or_else(|| {
            (
                ErrorKind::NotFound,
                format!("object has no {component} component"),
            )
        })?;
    serialized
        .map(Some)
        .ok_or_else(|| (ErrorKind::Internal, "component is not serializable".into()))
}

/// Resolves a game-object selector (UUID or name) against `scene`.
pub fn resolve_object(scene: &Scene, selector: &str) -> Result<GameObject, CommandError> {
    if let Ok(uuid) = Uuid::parse_str(selector) {
        return scene.find(uuid).ok_or_else(|| {
            (
                ErrorKind::NotFound,
                format!("no game object with id {uuid}"),
            )
        });
    }
    let mut matches = scene
        .objects()
        .filter(|game_object| scene.name(*game_object) == selector);
    let Some(first) = matches.next() else {
        return Err((
            ErrorKind::NotFound,
            format!("no game object named {selector:?}"),
        ));
    };
    if matches.next().is_some() {
        return Err((
            ErrorKind::Ambiguous,
            format!("multiple game objects named {selector:?}; use a UUID"),
        ));
    }
    Ok(first)
}

/// Resolves a component-type selector (UUID or type name) against the
/// component registry.
pub fn resolve_component_type(
    registries: &Registries,
    selector: &str,
) -> Result<Uuid, CommandError> {
    let components = registries.components();
    if let Ok(uuid) = Uuid::parse_str(selector) {
        if components.component(uuid).is_some() {
            return Ok(uuid);
        }
        return Err((
            ErrorKind::NotFound,
            format!("no component type with uuid {uuid}"),
        ));
    }
    let types = registries.types();
    let mut matches = components.components().filter(|(uuid, _)| {
        let name = component_type_name(&types, **uuid);
        name == selector || name.rsplit("::").next() == Some(selector)
    });
    let Some((first, _)) = matches.next() else {
        return Err((
            ErrorKind::NotFound,
            format!("no component type named {selector:?}"),
        ));
    };
    let first = *first;
    if matches.next().is_some() {
        return Err((
            ErrorKind::Ambiguous,
            format!("multiple component types named {selector:?}; use a UUID"),
        ));
    }
    Ok(first)
}

/// Returns the type names of the registered components on `game_object`, sorted,
/// as the registry keeps no order from one run to the next.
fn object_component_names(
    scene: &Scene,
    components: &ComponentTypeRegistry,
    types: &TypeRegistry,
    game_object: GameObject,
) -> Vec<String> {
    let component_types = scene.component_types(game_object);
    let mut names: Vec<_> = components
        .components()
        .filter(|(_, component)| component_types.contains(&component.component_type_id()))
        .map(|(uuid, _)| component_type_name(types, *uuid))
        .collect();
    names.sort();
    names
}

/// Returns the type names of the registered components `game_object` holds
/// disabled, sorted.
fn disabled_component_names(
    scene: &Scene,
    components: &ComponentTypeRegistry,
    types: &TypeRegistry,
    game_object: GameObject,
) -> Vec<String> {
    let component_types = scene.component_types(game_object);
    let mut names: Vec<_> = components
        .components()
        .filter(|(_, component)| {
            component_types.contains(&component.component_type_id())
                && !scene.is_component_enabled_dyn(game_object, component.as_ref())
        })
        .map(|(uuid, _)| component_type_name(types, *uuid))
        .collect();
    names.sort();
    names
}

/// The registered type name of the component type `uuid`, or the UUID when
/// the type is not reflected.
pub fn component_type_name(types: &TypeRegistry, uuid: Uuid) -> String {
    let name = types.type_info_by_id(uuid).and_then(|info| match info {
        TypeInfo::Struct(info) => Some(info.type_name),
        TypeInfo::Enum(info) => Some(info.type_name),
        TypeInfo::List(info) => Some(info.type_name),
        _ => None,
    });
    name.map(str::to_owned).unwrap_or_else(|| uuid.to_string())
}

/// `transform` as a response reports it.
pub fn transform_data(transform: &Transform) -> TransformData {
    let (roll, pitch, yaw) = transform.rotation.euler_angles();
    TransformData {
        position: [
            transform.position.x,
            transform.position.y,
            transform.position.z,
        ],
        rotation_quat: [
            transform.rotation.i,
            transform.rotation.j,
            transform.rotation.k,
            transform.rotation.w,
        ],
        rotation_euler_deg: [roll.to_degrees(), pitch.to_degrees(), yaw.to_degrees()],
        scale: [transform.scale.x, transform.scale.y, transform.scale.z],
    }
}
