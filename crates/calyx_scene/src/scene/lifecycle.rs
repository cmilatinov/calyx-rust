//! The scene's lifecycle passes: the per-frame prepare, the start and
//! update hooks, the reset hook a newly bound component runs, and the HUD
//! build. `HookTargets` picks the objects each hook visits.

use uuid::Uuid;

use crate::component::{Component, ComponentEventContext};
use crate::input::Input;
use crate::navigation::NavigationContext;
use crate::physics::PhysicsContext;
use crate::reflect::ReflectDefault;
use crate::registries::Registries;
use crate::resource::Resources;
use crate::scene::dropped_components::registered_type_name;
use crate::scene::hook_targets::HookTargets;
use crate::scene::{GameObject, Scene};

pub use self::hud::SceneHud;

mod hud;

impl Scene {
    /// Whether the hooks of `game_object`'s component of type `prototype`, the
    /// component registry's prototype, run: they are skipped while the scene
    /// holds that component disabled. Only types that opt in through
    /// [`Component::can_disable`] can be disabled, so every other type's
    /// hooks always run.
    pub(crate) fn runs_hooks(
        &self,
        game_object: GameObject,
        prototype: Option<&dyn Component>,
    ) -> bool {
        prototype.is_none_or(|prototype| self.is_component_enabled_dyn(game_object, prototype))
    }

    /// Flushes pending deletions and prepares the navigation meshes and the
    /// physics scene for the next frame.
    pub fn prepare(&mut self) {
        crate::profile_scope!("Scene prepare");
        self.flush_deletes();
        NavigationContext::prepare(self);
        PhysicsContext::prepare(self);
    }

    /// Invokes one-time start hooks for all components currently in the scene,
    /// except the components the scene holds disabled. A component disabled
    /// when the scene starts never runs its start hook, even once enabled.
    ///
    /// The navigation meshes come first, so that no hook changes the colliders
    /// they are generated from.
    pub fn start(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        NavigationContext::prepare(self);

        let registries = self.registries.clone();
        let component_registry = registries.components();
        let mut targets = HookTargets::new(self);

        for (type_uuid, hook) in component_registry.components_with_start() {
            let prototype = component_registry.component(type_uuid);
            let component = prototype.map(|prototype| prototype.component_type_id());
            targets.visit_holding(self, component, |scene, game_object| {
                if !scene.runs_hooks(game_object, prototype) {
                    return;
                }
                hook.start(ComponentEventContext {
                    registries: &registries,
                    scene,
                    game_object,
                });
            });
        }
    }

    /// Advances physics and all registered component update hooks for one
    /// frame. A component the scene holds disabled skips its update hook.
    pub fn update(&mut self, registries: &Registries, resources: &mut Resources, input: &Input) {
        crate::profile_scope!("Scene update");
        {
            crate::profile_scope!("Physics");
            let time = &resources.time;
            let physics_config = &resources.physics_configuration;
            PhysicsContext::update(self, time, physics_config);
        }
        let game_seconds = resources.time.delta_time * resources.time.time_scale;
        NavigationContext::update(self, game_seconds, resources.waits_for_background_work);
        crate::profile_scope!("Component updates");
        let component_registry = registries.components();

        // Collect once, grouped by archetype; each hook visits only the
        // objects holding its component. The root carries no behaviour.
        let mut targets = HookTargets::new(self);

        for (type_uuid, hook) in component_registry.components_with_update() {
            let prototype = component_registry.component(type_uuid);
            crate::profile_scope!("Update hook", hook_label(registries, type_uuid));
            let component = prototype.map(|prototype| prototype.component_type_id());
            targets.visit_holding(self, component, |scene, game_object| {
                if !scene.runs_hooks(game_object, prototype) {
                    return;
                }
                hook.update(
                    ComponentEventContext {
                        registries,
                        scene,
                        game_object,
                    },
                    resources,
                    input,
                );
            });
        }
    }

    /// Creates and binds a component by reflected type UUID.
    ///
    /// If the component type has a registered reset hook, the hook is executed
    /// after the instance is bound.
    pub fn bind_component_dyn(&mut self, game_object: GameObject, type_uuid: Uuid) {
        let type_registry = self.registries.types();
        let Some(meta) = type_registry.trait_meta::<ReflectDefault>(type_uuid) else {
            return;
        };
        let component_registry = self.registries.components();
        let Some(component) = component_registry.component(type_uuid) else {
            return;
        };
        let default_instance = meta.default();
        if self.bind_instance(game_object, component, default_instance) {
            // Call the registered reset if one exists for this component type.
            if let Some(hook) = component_registry.reset_component(type_uuid) {
                let assets = self.registries.clone();
                hook.reset(ComponentEventContext {
                    registries: &assets,
                    scene: self,
                    game_object,
                });
            }
        }
    }
}

/// Names a component type's hook scope in the profiler: the type's name
/// without its module path.
#[cfg_attr(calyx_no_profiling, allow(dead_code))]
pub(crate) fn hook_label(registries: &Registries, type_uuid: Uuid) -> String {
    match registered_type_name(&registries.types(), type_uuid) {
        Some(name) => name.rsplit("::").next().unwrap_or(&name).to_owned(),
        None => type_uuid.to_string(),
    }
}
