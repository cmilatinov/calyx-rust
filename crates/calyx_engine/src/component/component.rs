#![allow(missing_docs)]

use legion::storage::ComponentTypeId;
use legion::world::{Entry, EntryMut, EntryRef, SubWorld};
use legion::World;
use std::marker::PhantomData;

use calyx_engine_derive::reflect_trait;
pub use calyx_engine_derive::Component;

use crate as calyx_engine;
use crate::input::Input;
use crate::reflect::{Reflect, TraitMeta, TraitMetaFrom};
use crate::registries::Registries;
use crate::render::Gizmos;
use crate::resource::Resources;
use crate::scene::{GameObject, IdRemap, Scene};
use crate::ui::{UiArena, UiNodeHandle, UiRect};
use crate::utils::{TypeUuid, TypeUuidDynamic};

/// Provides type-erased access to a concrete component stored in a Legion entity.
///
/// This trait is automatically implemented by `#[derive(Component)]`. It bridges
/// the gap between Legion's typed storage and the engine's trait-object component
/// model, enabling serialization, reflection, dynamic binding, and editor UI.
///
/// Most component authors should not implement this manually. Derive
/// `Component`, `Reflect`, and `TypeUuid`, then opt into lifecycle traits with
/// reflection attributes:
///
/// ```ignore
/// #[derive(TypeUuid, Serialize, Deserialize, Component, Reflect)]
/// #[reflect(Component, ComponentStart, ComponentUpdate, ComponentReset)]
/// struct PlayerController {
///     speed: f32,
/// }
/// ```
///
/// `ComponentInstance` methods operate on the concrete component stored in the
/// `Scene` ECS world. The component registry keeps prototype instances that use
/// these methods to find, serialize, deserialize, and bind real component values
/// without knowing their Rust type at the call site.
pub trait ComponentInstance: Reflect {
    /// Returns the Legion `ComponentTypeId` for the concrete component type.
    fn component_type_id(&self) -> ComponentTypeId;

    /// Returns a shared reference to this component type on the given entity,
    /// or `None` if the entity does not have it.
    fn get_instance<'a>(&self, entry: &'a EntryRef) -> Option<&'a dyn Component>;

    /// Returns an exclusive reference to this component type on the given entity,
    /// or `None` if the entity does not have it.
    fn get_instance_mut<'a>(&self, entry: &'a mut Entry) -> Option<&'a mut dyn Component>;

    /// Add a new component instance, carried as `Box<dyn Reflect>`, to the entity.
    /// Returns `true` if the downcast to the concrete type succeeded.
    fn bind_instance(&self, entry: &mut Entry, instance: Box<dyn Reflect>) -> bool;

    /// Splits `world` in two: the first half allows access only to this
    /// component type, the second to every other type. Both halves borrow
    /// `world` mutably, so nothing else reaches it while they live.
    fn split_world<'w>(&self, world: &'w mut World) -> (SubWorld<'w>, SubWorld<'w>);

    /// Returns an exclusive reference to this component type through an
    /// entry of a world split by [`Self::split_world`], or `None` if the
    /// entity does not have it or the entry's world cannot write it.
    fn split_instance_mut<'a>(&self, entry: EntryMut<'a>) -> Option<&'a mut dyn Component>;

    /// Remove this component type from the entity.
    fn remove_instance(&self, entry: &mut Entry);

    /// Serialize this component's current state to JSON.
    fn serialize(&self) -> Option<serde_json::Value>;

    /// Deserialize a component from JSON, returning an owned `Box<dyn Reflect>`.
    ///
    /// # Errors
    ///
    /// Returns the serde error when `value` does not match the component's
    /// serialized shape.
    fn deserialize(&self, value: &serde_json::Value)
        -> Result<Box<dyn Reflect>, serde_json::Error>;

    /// Deserializes a component like [`Self::deserialize`], with every
    /// [`GameObjectRef`](crate::scene::GameObjectRef) in it remapped through
    /// `remap`, from old object ids to new ones.
    ///
    /// The `Component` derive implements it with
    /// [`deserialize_remapped`](crate::scene::deserialize_remapped), which
    /// carries `remap` in the deserializer itself.
    ///
    /// # Errors
    ///
    /// Returns the serde error when `value` does not match the component's
    /// serialized shape.
    fn deserialize_remapped(
        &self,
        value: &serde_json::Value,
        remap: &IdRemap,
    ) -> Result<Box<dyn Reflect>, serde_json::Error>;

    /// Convenience: deserialize JSON and assign the result to `self` in place.
    fn deserialize_in_place(&mut self, value: &serde_json::Value) -> bool {
        match self.deserialize(value) {
            Ok(value) => self.assign(value),
            Err(err) => {
                log::warn!(
                    "Failed to deserialize component {}: {err}",
                    self.type_name()
                );
                false
            }
        }
    }
}

/// Context passed to the hooks that change the scene: start, update and
/// reset, and to [`Component::destroy`].
///
/// Provides mutable access to the scene and identifies which game object the
/// component belongs to. Registry access is included for asset/type lookups.
/// The HUD and gizmo hooks, which only read the scene, get a
/// [`ComponentReadContext`] instead.
///
/// The context is intentionally short-lived. It is safe to query or mutate the
/// scene during the current lifecycle call, but callers should not stash
/// references borrowed from `ctx.scene` beyond the function body. Store stable
/// handles such as `GameObject`, `GameObjectRef`, asset references, or UUIDs
/// instead.
///
/// `registries` are read-only in component callbacks. Use them for component
/// metadata, type information, and asset lookup. Component callbacks should not
/// register new component or asset types at runtime.
pub struct ComponentEventContext<'a> {
    /// Read-only registries for asset, type, and component metadata lookups.
    pub registries: &'a Registries,
    /// Mutable access to the scene currently invoking the lifecycle hook.
    pub scene: &'a mut Scene,
    /// The game object that owns the component whose hook is being invoked.
    pub game_object: GameObject,
}

/// Context passed to the hooks that only read the scene: [`ComponentHud`]
/// and [`ComponentGizmos`].
///
/// It carries what [`ComponentEventContext`] carries, with the scene shared:
/// the HUD painter and the scene renderer run these hooks on a scene they
/// only read.
#[derive(Clone, Copy)]
pub struct ComponentReadContext<'a> {
    /// Read-only registries for asset, type, and component metadata lookups.
    pub registries: &'a Registries,
    /// The scene currently invoking the hook.
    pub scene: &'a Scene,
    /// The game object that owns the component whose hook is being invoked.
    pub game_object: GameObject,
}

/// Marker and infrequent lifecycle hooks for a game component.
///
/// A component's usual lifecycle is:
///
/// 1. A value is constructed from defaults, deserialization, or gameplay code.
/// 2. The value is bound to a `GameObject`.
/// 3. If the type reflects `ComponentReset`, `reset` runs once after binding.
/// 4. If the type reflects `ComponentStart`, `start` runs once when the scene starts.
/// 5. Each simulation frame runs `Scene::prepare`, then `Scene::update`, which
///    calls reflected `ComponentUpdate` hooks for the components the scene
///    holds enabled; see [`Component::can_disable`].
/// 6. When removed, `destroy` runs before the component leaves the object.
///
/// Physics is stepped inside scene preparation/update code before component
/// update hooks observe the frame's simulation state. Components should read
/// collision/contact results from the scene physics context during `update` and
/// write forces or transforms for the next simulation step.
///
/// Editor gizmos are the opt-in [`ComponentGizmos`] hook.
#[allow(unused, missing_docs)]
#[reflect_trait]
pub trait Component: TypeUuidDynamic + ComponentInstance {
    /// Whether the scene can switch this component off. Defaults to `false`.
    ///
    /// A component type opts in by returning `true` once every system that
    /// consumes it skips a disabled instance, as camera selection and
    /// physics do. The scene skips the [`ComponentStart`], [`ComponentUpdate`]
    /// and [`ComponentHud`] hooks of a disabled component, so a project
    /// component whose hooks are its only consumers can opt in from its own
    /// `impl Component`. Only then does the inspector show its enabled checkbox,
    /// and only then do [`Scene::set_component_enabled`] and `calyx_ctl
    /// component disable` accept it. The method is on the prototype the
    /// component registry keeps, so callers holding only a type UUID ask
    /// [`ComponentTypeRegistry::can_disable`](crate::component::ComponentTypeRegistry::can_disable).
    fn can_disable(&self) -> bool {
        false
    }

    /// Called when the component is removed from a game object.
    ///
    /// Use this to detach child objects, release runtime-only resources, or
    /// unregister scene-side relationships. Asset handles and ordinary owned
    /// Rust values normally clean themselves up through `Drop`.
    fn destroy(&mut self, ctx: ComponentEventContext) {}
}

/// A typed handle to the component of type `T` on one game object, given to
/// every hook. The HUD and gizmo hooks only read through it.
///
/// The component stays in the scene's ECS world while its hook runs, so the
/// hook reads and writes it through this handle and the scene the hook was
/// given, one access at a time. A hook therefore never holds its component
/// and the scene mutably at once, and the stored component is the only copy:
/// writes through the handle and writes through `ctx.scene`, by the hook or by
/// anything it calls, apply at once and in the order they are made, so none
/// of them can overwrite another. Once the hook removes its own component,
/// the handle reads and writes nothing; once it replaces it, the handle
/// reaches the replacement.
///
/// `HookTarget` is `Copy`, and only names the game object. A hook can pass
/// it on, but should not keep it past the call: store a
/// [`GameObjectRef`](crate::scene::GameObjectRef) instead.
pub struct HookTarget<T> {
    game_object: GameObject,
    _component: PhantomData<fn() -> T>,
}

impl<T> Clone for HookTarget<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for HookTarget<T> {}

impl<T> std::fmt::Debug for HookTarget<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HookTarget")
            .field("game_object", &self.game_object)
            .field("component", &std::any::type_name::<T>())
            .finish()
    }
}

impl<T: Component + 'static> HookTarget<T> {
    /// The handle to `game_object`'s component of type `T`, whether or not
    /// the object has one.
    pub fn new(game_object: GameObject) -> Self {
        Self {
            game_object,
            _component: PhantomData,
        }
    }

    /// The game object whose component this handle reaches.
    pub fn game_object(self) -> GameObject {
        self.game_object
    }

    /// Reads the component through `reader`, or returns `None` when the
    /// object no longer has it.
    pub fn read<R>(self, scene: &Scene, reader: impl FnOnce(&T) -> R) -> Option<R> {
        scene.read_component::<T, R, _>(self.game_object, reader)
    }

    /// Writes the component through `writer`, as [`Scene::write_component`]
    /// does, or returns `None` when the object no longer has it.
    pub fn write<R>(self, scene: &mut Scene, writer: impl FnOnce(&mut T) -> R) -> Option<R> {
        scene.write_component::<T, R>(self.game_object, writer)
    }

    /// Whether the object has the component.
    pub fn exists(self, scene: &Scene) -> bool {
        self.read(scene, |_| ()).is_some()
    }
}

/// One-time hook invoked when a scene begins runtime simulation.
///
/// Discovered via `#[reflect(ComponentStart)]`. The scene calls it once for
/// every game object holding the component, except one whose component the
/// scene holds disabled, before the scene's first physics preparation and
/// frame update. A component disabled when the scene starts skips the hook,
/// and does not run it later once enabled.
///
/// `this` reaches the object's own component; see [`HookTarget`] and
/// [`ComponentUpdate`].
#[allow(missing_docs)]
pub trait ComponentStart: Component + Sized + 'static {
    fn start(this: HookTarget<Self>, ctx: ComponentEventContext);
}

/// Per-frame update hook, discovered via `#[reflect(ComponentUpdate)]`.
///
/// The hook is an associated function, not a method: it gets no `self`.
/// `this` is a handle to the object's own component, which stays in the
/// scene's ECS world while the hook runs, because the hook also gets
/// `&mut Scene` and a `&mut self` into the world would alias it. Read and
/// write the component through `this` and `ctx.scene`; every write applies at
/// once, in the order the hook makes it (see [`HookTarget`]).
///
/// Typical usage:
///
/// ```ignore
/// impl ComponentUpdate for PlayerController {
///     fn update(
///         this: HookTarget<Self>,
///         ctx: ComponentEventContext,
///         resources: &mut Resources,
///         input: &Input,
///     ) {
///         let Some(speed) = this.read(ctx.scene, |controller| controller.speed) else {
///             return;
///         };
///         if input.action("jump").just_pressed() {
///             this.write(ctx.scene, |controller| controller.jumps += 1);
///         }
///     }
/// }
/// ```
#[allow(missing_docs)]
pub trait ComponentUpdate: Component + Sized + 'static {
    /// Runs once per simulated frame for every game object holding the
    /// component, except one whose component the scene holds disabled.
    ///
    /// `resources` contains global runtime state such as time and networking.
    /// `input` is the active frame input view. Update hooks are skipped when the
    /// scene manager is not simulating.
    fn update(
        this: HookTarget<Self>,
        ctx: ComponentEventContext,
        resources: &mut Resources,
        input: &Input,
    );
}

/// Runtime HUD hook, discovered via `#[reflect(ComponentHud)]`.
///
/// `this` reaches the object's own component, as in the other hooks; the hook
/// reads it with `this.read(ctx.scene, ..)`. The hook gets a
/// [`ComponentReadContext`]: it only reads the scene. Implementations build
/// the component's HUD into `ui`, laid out for `viewport`, or return `None` to
/// draw nothing this frame.
///
/// The hook runs once per frame after the scene update, for every game object
/// holding the component, except one whose component the scene holds
/// disabled. The player and the editor's Game panel paint the result over the
/// game view through [`SceneHud`](crate::scene::SceneHud), so the HUD reads
/// the same frame the view shows. Gameplay belongs in `ComponentUpdate`.
#[allow(missing_docs)]
pub trait ComponentHud: Component + Sized + 'static {
    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        ui: &mut UiArena,
        viewport: UiRect,
    ) -> Option<UiNodeHandle>;
}

/// Editor gizmo hook, discovered via `#[reflect(ComponentGizmos)]`.
///
/// The scene view asks only the objects holding a component type that
/// reflects it, so a scene of thousands of meshes and colliders pays for its
/// few lights, cameras and volumes rather than for every object. The hook
/// gets a [`ComponentReadContext`]: it visualizes state and never changes
/// the scene. `this` reaches the object's own component, as in the other
/// hooks.
#[allow(missing_docs)]
pub trait ComponentGizmos: Component + Sized + 'static {
    fn draw_gizmos(this: HookTarget<Self>, ctx: ComponentReadContext, gizmos: &mut Gizmos);
}

/// One-time initialization hook called after a component is bound to a game object.
///
/// Discovered via `#[reflect(ComponentReset)]`. Use this to initialize related
/// scene state that depends on the owning game object existing, such as syncing
/// a rigid body from the current transform or creating helper child objects.
/// `this` reaches the object's own component, as in [`ComponentUpdate`].
///
/// `reset` runs after binding, before normal per-frame updates. It may also run
/// when editor tooling rebinds or reconstructs a component, so implementations
/// should be idempotent where possible.
#[allow(missing_docs)]
pub trait ComponentReset: Component + Sized + 'static {
    /// Initialize scene-side state for the component's owning game object.
    fn reset(this: HookTarget<Self>, ctx: ComponentEventContext);
}

/// Declares the reflected hook of one hook trait: the hook, monomorphized for
/// one component type, so the scene calls it without a prototype instance.
/// The call runs the hook only when `ctx.game_object` holds the component,
/// and otherwise returns the default of the hook's result.
macro_rules! reflect_hook {
    (
        $(#[$meta:meta])*
        $name:ident: $hook_trait:ident::$hook:ident(
            $context:ident $(, $arg:ident: $arg_ty:ty)*
        ) $(-> $ret:ty)?
    ) => {
        $(#[$meta])*
        #[derive(Clone, TypeUuid)]
        pub struct $name {
            $hook: fn($context $(, $arg_ty)*) $(-> $ret)?,
        }

        impl $name {
            /// Runs the hook on `ctx.game_object`'s component, when it has one.
            pub fn $hook(&self, ctx: $context $(, $arg: $arg_ty)*) $(-> $ret)? {
                (self.$hook)(ctx $(, $arg)*)
            }
        }

        impl TraitMeta for $name {}

        impl<T: $hook_trait> TraitMetaFrom<T> for $name {
            fn trait_meta() -> Self {
                Self {
                    $hook: |ctx $(, $arg)*| {
                        let this = HookTarget::<T>::new(ctx.game_object);
                        if this.exists(ctx.scene) {
                            T::$hook(this, ctx $(, $arg)*)
                        } else {
                            Default::default()
                        }
                    },
                }
            }
        }
    };
}

reflect_hook! {
    /// Reflected [`ComponentStart`] hook of one component type.
    ReflectComponentStart: ComponentStart::start(ComponentEventContext)
}

reflect_hook! {
    /// Reflected [`ComponentUpdate`] hook of one component type.
    ReflectComponentUpdate: ComponentUpdate::update(
        ComponentEventContext,
        resources: &mut Resources,
        input: &Input
    )
}

reflect_hook! {
    /// Reflected [`ComponentReset`] hook of one component type.
    ReflectComponentReset: ComponentReset::reset(ComponentEventContext)
}

reflect_hook! {
    /// Reflected [`ComponentHud`] hook of one component type.
    ReflectComponentHud: ComponentHud::build_hud(
        ComponentReadContext,
        ui: &mut UiArena,
        viewport: UiRect
    ) -> Option<UiNodeHandle>
}

reflect_hook! {
    /// Reflected [`ComponentGizmos`] hook of one component type.
    ReflectComponentGizmos: ComponentGizmos::draw_gizmos(
        ComponentReadContext,
        gizmos: &mut Gizmos
    )
}
