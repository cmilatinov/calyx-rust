//! Components: the registered types, setting, adding, and the
//! enabled state.

use calyx_engine::component::ComponentTypeRegistry;
use calyx_engine::component::{Component, ComponentID};
use calyx_engine::remote::{component_type_name, resolve_component_type, resolve_object};
use calyx_engine::scene::{GameObject, Scene};
use calyx_engine::utils::TypeUuid;
use calyx_remote_protocol::response::{
    ComponentEnabledResponse, ComponentTypeEntry, ListComponentTypesResponse,
};
use calyx_remote_protocol::ErrorKind;
use uuid::Uuid;

use super::{respond, CommandResult};
use crate::commands;
use crate::EditorApp;

impl EditorApp {
    pub(super) fn remote_list_component_types(&self) -> ListComponentTypesResponse {
        let components = self.state.session.game.registries.components();
        let types = self.state.session.game.registries.types();
        let component_types = components
            .components()
            .map(|(uuid, _)| ComponentTypeEntry {
                uuid: uuid.to_string(),
                name: component_type_name(&types, *uuid),
            })
            .collect();
        ListComponentTypesResponse { component_types }
    }

    pub(super) fn remote_set_component(
        &mut self,
        object: &str,
        component: &str,
        value: &serde_json::Value,
    ) -> CommandResult {
        let type_uuid = resolve_component_type(&self.state.session.game.registries, component)?;
        let game_object =
            resolve_object(self.state.session.game.scenes.simulation_scene(), object)?;
        // A handle of its own, so the prototype outlives the session's borrow.
        let registries = self.state.session.game.registries.clone();
        let registry = registries.components();
        let prototype = registry.component(type_uuid).ok_or_else(|| {
            (
                ErrorKind::NotFound,
                format!("unknown component {type_uuid}"),
            )
        })?;
        commands::edit_scene(&mut self.state.session, "Set component", |scene| {
            set_component_value(scene, game_object, type_uuid, prototype, value)
        })
    }

    pub(super) fn remote_add_component(&mut self, object: &str, component: &str) -> CommandResult {
        let type_uuid = resolve_component_type(&self.state.session.game.registries, component)?;
        let game_object =
            resolve_object(self.state.session.game.scenes.simulation_scene(), object)?;
        commands::add_component(&mut self.state.session, game_object, type_uuid)
            .map_err(|error| (ErrorKind::BadRequest, error))?;
        Ok(Some(serde_json::Value::Null))
    }

    pub(super) fn remote_get_component_enabled(
        &self,
        object: &str,
        component: &str,
    ) -> CommandResult {
        let type_uuid = resolve_component_type(&self.state.session.game.registries, component)?;
        let scene = self.state.session.game.scenes.simulation_scene();
        let game_object = resolve_object(scene, object)?;
        let registry = self.state.session.game.registries.components();
        let prototype = registry.component(type_uuid).ok_or_else(|| {
            (
                ErrorKind::NotFound,
                format!("unknown component {type_uuid}"),
            )
        })?;
        if scene
            .read_component_dyn(game_object, prototype, |_| ())
            .is_none()
        {
            return Err((
                ErrorKind::NotFound,
                format!("object has no {component} component"),
            ));
        }
        respond(ComponentEnabledResponse {
            enabled: scene.is_component_enabled_dyn(game_object, prototype),
        })
    }

    pub(super) fn remote_set_component_enabled(
        &mut self,
        object: &str,
        component: &str,
        enabled: bool,
    ) -> CommandResult {
        let type_uuid = resolve_component_type(&self.state.session.game.registries, component)?;
        ensure_can_disable(
            &self.state.session.game.registries.components(),
            type_uuid,
            component,
        )?;
        let game_object =
            resolve_object(self.state.session.game.scenes.simulation_scene(), object)?;
        if !commands::set_component_enabled(
            &mut self.state.session,
            game_object,
            type_uuid,
            enabled,
        ) {
            return Err((
                ErrorKind::NotFound,
                format!("object has no {component} component"),
            ));
        }
        Ok(Some(serde_json::Value::Null))
    }
}

/// Replaces `game_object`'s `prototype` component with `value`. A
/// [`ComponentID`] value must keep the object's id, which the scene keeps
/// read-only.
fn set_component_value(
    scene: &mut Scene,
    game_object: GameObject,
    type_uuid: Uuid,
    prototype: &dyn Component,
    value: &serde_json::Value,
) -> CommandResult {
    // The scene puts the object's id back after any write, so a value that
    // omits the id still keeps it; a value naming another id is a mistake
    // the client hears about.
    let indexed_id = (type_uuid == ComponentID::type_uuid()).then(|| scene.uuid(game_object));
    if let Some(indexed_id) = indexed_id {
        let requested = value.get("id").and_then(serde_json::Value::as_str);
        if let Some(requested) = requested {
            if requested.parse::<Uuid>() != Ok(indexed_id) {
                return Err((
                    ErrorKind::BadRequest,
                    format!("game object ids are immutable; expected {indexed_id}"),
                ));
            }
        }
    }

    let Some(deserialized) = scene.write_component_dyn(game_object, prototype, |instance| {
        instance.deserialize_in_place(value)
    }) else {
        return Err((
            ErrorKind::NotFound,
            format!("object has no {} component", prototype.type_name()),
        ));
    };
    if !deserialized {
        return Err((
            ErrorKind::BadRequest,
            "value does not deserialize into the component type".into(),
        ));
    }
    Ok(Some(serde_json::Value::Null))
}

/// Refuses, as a bad request, a component type `component` (type UUID
/// `type_uuid`) that does not opt in to disabling.
fn ensure_can_disable(
    registry: &ComponentTypeRegistry,
    type_uuid: Uuid,
    component: &str,
) -> Result<(), (ErrorKind, String)> {
    if registry.can_disable(type_uuid) {
        return Ok(());
    }
    Err((
        ErrorKind::BadRequest,
        format!(
            "{component} cannot be disabled: only components whose systems honor the enabled state support it"
        ),
    ))
}

#[cfg(test)]
mod tests;
