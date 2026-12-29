# Components

Components are Legion ECS components with a reflected, type-erased side, so
the editor, scene files and project code handle them by type UUID. Lifecycle
hooks are opt-in traits that the scene runs only on the objects holding the
component.

Code: `crates/calyx_scene/src/component/` (`component.rs` for the traits and
`HookTarget`), `crates/calyx_scene/src/component/component_type_registry.rs`,
`crates/calyx_scene/src/scene/lifecycle.rs` (the passes that run the hooks),
`crates/calyx_scene/src/scene/hook_targets.rs`.

## Declaring a component

One attribute declares a component:

```rust
#[component(uuid = "21b467c0-9409-4a7f-b750-418809609eb1", hooks(Start, Update), can_disable)]
#[derive(Clone, Default)]
#[reflect_attr(name = "Tank Controller")]
#[serde(default)]
pub struct ComponentTankController { /* ... */ }
```

- `#[component]` derives `Serialize`, `Deserialize` and `Reflect`, gives
  the type its type UUID and implements `Component` and the storage trait.
  The type implements `Default` itself, which the component registry builds
  its prototype from.
- `uuid` is required: saved scenes and prefabs name the component's type by
  it, so it never changes.
- `hooks(...)` registers the hooks the type implements, out of `Start`,
  `Update`, `Reset`, `Hud` and `Gizmos`.
- `can_disable` lets the scene switch the component off
  ([Component Enabled State](component-enabled-state.md)).
- `#[reflect(...)]` below it registers further traits, such as
  `PostProcessEffect`; `#[reflect_attr]`, `#[reflect_skip]` and
  `#[serde(...)]` work as on any reflected, serialized type.
- The generated code reaches `serde`, `serde_json`, `legion` and
  `inventory` through the hidden `calyx_engine::__private` module, so a game
  crate declares components with `calyx_engine` as its only dependency.

## Traits

- `Component` covers `destroy` and `can_disable`; `#[component]`
  implements it.
- `ComponentStorage`, also implemented by `#[component]`, binds, reads,
  removes and serializes a component type-erased. It is the ECS plumbing
  behind `Component`, a supertrait reachable only through
  `calyx_engine::__private`, and no type implements it by hand.
- `ComponentStart`, `ComponentUpdate`, `ComponentReset`, `ComponentHud` and
  `ComponentGizmos` are separate hook traits, each implemented by hand and
  registered by naming it in `hooks(...)`.
- The component type registry (`ComponentTypeRegistry`) keeps each hook as its
  reflected function (`ReflectComponentUpdate` and the others), not as a hook
  call on the registry's default prototype instance. The `reflect_hook!`
  macro in `component.rs` generates the hook structs of start, update
  and reset from their trait and signature. Those of the HUD and gizmos are
  written out below it.

## Hooks

- Hooks are associated functions with no `self`. The scene runs each one only
  on the objects holding its component, skipping whole archetypes that lack
  it; an object gaining or losing the component during the pass is visited as
  it then is.
- Every hook gets `this: HookTarget<Self>`, a typed handle to the object's
  own component, which stays in the ECS world while the hook runs.
- A hook reads its component with `this.read(ctx.scene, ..)`, and start,
  update and reset write it with `this.write(ctx.scene, ..)`. The stored
  component is the only copy, so writes through the handle and through
  `ctx.scene` apply at once and in call order, and after the hook removes or
  replaces its component the handle reaches nothing or the replacement.
- Start, update and reset change the scene, so they get a
  `ComponentEventContext`: `&mut Scene`, the registries and the game object.
  Update also gets the resources and the frame's input.
- HUD and gizmos only read the scene, so they get a `ComponentReadContext`:
  the same fields with `&Scene`. The HUD painter and the scene renderer run
  them on a scene they only read. The HUD hook also gets a `UiContext`, which
  has the theme and measures text, and the view's rectangle, and returns an
  `Element`. Its second method, `theme`, returns the component's design system.
- The HUD itself is in [HUD / Runtime UI Architecture](../hud-ui/architecture.md).
- The scene view asks for gizmos only on the objects holding a type that
  reflects `ComponentGizmos`, skipping whole archetypes without one.
- `ComponentGizmos::CATEGORY` says what the gizmos are about: colliders, lights,
  cameras, navigation, animation or, unless a type says otherwise, informational. The user
  hides categories in the Scene view's toolbar, and the hook of a hidden one is
  not called.
- `Component::destroy` is a method on the component, not a hook trait, and
  nothing calls it yet.
- `Scene::start`, `Scene::update` and `Scene::build_hud` skip the hooks of a
  disabled component.

## Built-in components

Transform, Camera, ThirdPersonCamera, CameraPath, Mesh, SkinnedMesh, Collider,
RigidBody, DirectionalLight, PointLight, SpotLight, AmbientLight, SkyLight,
GlobalIlluminationVolume
([Global Illumination](../rendering/global-illumination.md)),
Animator, LimbIk, LookAtIk, FootIk ([Animation](animation.md)), Bone, ParticleSystem ([Particles](../rendering/particles.md)),
Terrain ([Terrain](../rendering/terrain.md)), Water
([Water](../rendering/water.md)), Foliage ([Foliage](../rendering/foliage.md)),
GrassField ([Grass](../rendering/grass.md)), AudioSource, AudioListener
([Audio](../engine/audio.md)), NavMeshSurface, NavMeshAgent
([Navigation](../engine/navigation.md)), GlobalPostProcessVolume,
LocalPostProcessVolume and the post-process effect components
([Post-Processing Architecture](../post-processing/architecture.md)), and the
network components in `net/component/` ([Networking](../net/networking.md)).

## Camera path

`ComponentCameraPath` (`component/camera_path.rs`) flies its object, usually a
camera, in play along a Catmull-Rom curve through the children of its `path`
object, in hierarchy order, easing between the children's rotations, over
`duration` seconds, `looping` or stopping at the last stop.

- Several objects can follow one path.
- Its gizmo draws while the follower, the path object or a stop is selected
  (`Gizmos::selected_object`).
- The curve math (`math::cubic_bezier`, `math::catmull_rom_to_bezier`,
  `math::catmull_rom`) is shared with `Gizmos::cubic_bezier` and
  `Gizmos::catmull_rom`.

## Post-process effect components

The effect components (`ComponentTonemap`, `ComponentBloom`,
`ComponentAmbientOcclusion`, `ComponentDepthOfField`, `ComponentColorGrading`,
`ComponentVignette`, `ComponentAntiAliasing`, `ComponentFog` and
`ComponentOutline`, in `component/post_process/`) sit beside a global or local
volume on its game object and hold authoring data only. A project adds its own
by deriving `PostProcessEffect` and implementing `BlendEffect`, as the
sandbox's [fog of war](../sandbox/gameplay.md#fog-of-war) does, which also
holds what a side sees, set every frame and never saved. A volume's `profile`
references a
`PostProcessProfile` asset (`assets/post_process_profile/`) whose entries they
override, and the passes in `render/postprocess/` read them through
`PostProcessSettings`.
