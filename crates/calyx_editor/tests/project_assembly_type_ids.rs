//! Reflection downcasts compare `TypeId`s, and the editor runs them on values
//! the project assembly creates. The assembly is a DLL that links its own
//! copy of `calyx_engine`, so these tests load the sandbox assembly the way the
//! editor does and check that engine types keep their `TypeId` on both sides
//! of that boundary: trait metadata the assembly registers, and engine-typed
//! fields of components the assembly constructs, downcast in the editor. It
//! also checks that a prefab id remap reaches a component the assembly
//! deserializes, that the post-process pass the assembly registers builds
//! for the editor's registries and reads its settings, and that a thread that
//! loaded an asset through the assembly ends cleanly after the assembly
//! unloads.

// wgpu's nested handle types exceed the default trait-solver depth when
// checking that the registries a test thread takes are Send.
#![recursion_limit = "256"]

use calyx_engine::component::ReflectComponent;
use calyx_engine::plugin::{self, PluginEngineBuild, PluginMain};
use calyx_engine::reflect::type_registry::TypeRegistry;
use calyx_engine::reflect::{Reflect, ReflectDefault, TypeInfo};
use calyx_engine::scene::{GameObjectRef, IdRemap};
use libloading::Library;
use std::any::TypeId;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// The target directory this test binary was built into, which is the one
/// the editor builds the assembly into.
fn target_dir() -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR"))
        .parent()
        .expect("the test scratch directory sits inside the target directory")
        .to_path_buf()
}

/// Builds the sandbox assembly with the editor's own cargo arguments and the
/// test build's engine features, once per test run, and returns the path of
/// its library.
fn sandbox_assembly() -> &'static Path {
    static ASSEMBLY: OnceLock<PathBuf> = OnceLock::new();
    // This test binary links engine with the `test-support` feature its
    // dev-dependency enables, so the assembly needs the same engine build.
    ASSEMBLY.get_or_init(|| build_assembly("sandbox", &["--features", "calyx_engine/test-support"]))
}

/// Builds the assembly of the workspace's project `name` with the editor's own
/// cargo arguments followed by `extra`, and returns the path of its library.
fn build_assembly(name: &str, extra: &[&str]) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the editor sits inside the workspace's crates folder");
    let target = target_dir();
    let args = calyx_editor::test_support::project_assembly_build_args("dev", &target);
    let output = Command::new(env!("CARGO"))
        .current_dir(root.join(name))
        .args(&args)
        .args(extra)
        .output()
        .expect("cargo runs");
    assert!(
        output.status.success(),
        "building the {name} assembly failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let library = target
        .join("debug")
        .join(libloading::library_filename(name));
    assert!(library.exists(), "{} was built", library.display());
    library
}

/// A host registry holding the editor's types and the sandbox assembly's,
/// registered through the assembly's `plugin_main` as the editor does.
///
/// The library is returned alongside so it stays loaded while the
/// registrations, whose code lives in it, are used, with the engine build
/// the assembly registered through.
fn load_sandbox() -> (Library, TypeRegistry, PluginEngineBuild) {
    load(sandbox_assembly())
}

/// As [`load_sandbox`], for the assembly at `path`.
fn load(path: &Path) -> (Library, TypeRegistry, PluginEngineBuild) {
    let library = unsafe { Library::new(path) }.expect("the assembly loads");
    let mut registry = TypeRegistry::new();
    let plugin_main: PluginMain = unsafe {
        *library
            .get::<PluginMain>(b"plugin_main\0")
            .expect("the assembly exports plugin_main")
    };
    let engine_build = plugin::register_plugin(&mut registry, |types| plugin_main(types));
    (library, registry, engine_build)
}

/// The type UUID the assembly registered for the type named `type_name`.
fn type_uuid_named(registry: &TypeRegistry, type_name: &str) -> uuid::Uuid {
    registry
        .types
        .iter()
        .find(|(_, registration)| match &registration.type_info {
            TypeInfo::Struct(info) => info.type_name == type_name,
            _ => false,
        })
        .map(|(id, _)| *id)
        .unwrap_or_else(|| panic!("the assembly registers {type_name}"))
}

#[test]
fn the_sandbox_assembly_links_the_editors_engine_build() {
    let (_library, _registry, engine_build) = load_sandbox();
    // `register_crate` records the id the assembly's engine gives its build;
    // `Same` means it equals the editor's.
    assert_eq!(engine_build, PluginEngineBuild::Same);
}

/// Without the `test-support` feature the demos link another engine build than
/// this test binary, on the same build of `calyx_core`.
#[test]
fn an_assembly_that_shares_only_the_editors_core_links_another_engine() {
    let (_library, registry, engine_build) = load(&build_assembly("demos", &[]));
    let (id, _) = registry
        .types
        .iter()
        .find(|(_, registration)| match &registration.type_info {
            TypeInfo::Struct(info) => info.type_name.starts_with("demos::"),
            _ => false,
        })
        .expect("the demos register a struct");
    // `ReflectDefault` belongs to `calyx_core` and `ReflectComponent` to
    // `calyx_engine`, and each downcasts only when both sides share its crate.
    assert!(registry.trait_meta::<ReflectDefault>(*id).is_some());
    assert!(registry.trait_meta::<ReflectComponent>(*id).is_none());

    assert_eq!(engine_build, PluginEngineBuild::Other);
}

#[test]
fn engine_types_keep_their_type_id_across_the_assembly_boundary() {
    let (_library, registry, _) = load_sandbox();
    let sentry = type_uuid_named(&registry, "sandbox::sentry::ComponentSentry");

    // Trait metadata the assembly built downcasts in the editor.
    let default = registry
        .trait_meta::<ReflectDefault>(sentry)
        .expect("the assembly's ReflectDefault downcasts in the editor");
    let component = registry
        .trait_meta::<ReflectComponent>(sentry)
        .expect("the assembly's ReflectComponent downcasts in the editor");

    // A component the assembly constructs, read through its reflected field.
    let instance: Box<dyn Reflect> = default.default();
    assert!(component.get(instance.as_ref()).is_some());
    let Some(TypeInfo::Struct(info)) = registry.type_info_by_id(sentry) else {
        panic!("the sentry is a struct");
    };
    let target = info
        .field("target")
        .expect("the sentry reflects its target")
        .get_reflect(instance.as_ref())
        .expect("the target field reads");

    // The assembly's vtable reports the `TypeId` its copy of engine assigns to
    // `GameObjectRef`; it is the one the editor assigns.
    assert_eq!(target.as_any().type_id(), TypeId::of::<GameObjectRef>());
    assert!(target.as_any().downcast_ref::<GameObjectRef>().is_some());
    assert!(target.downcast_ref::<GameObjectRef>().is_some());
    assert!(target.downcast_ref::<f32>().is_none());

    // The project type itself is not one the editor knows.
    assert_ne!(instance.as_any().type_id(), TypeId::of::<GameObjectRef>());
    assert!(instance.downcast_ref::<GameObjectRef>().is_none());
}

/// Prefab instantiation in the editor remaps the object ids a project
/// component holds. The component deserializes in the assembly's code, so the
/// remap has to reach it through the call and not through state in the
/// editor's copy of engine.
#[test]
fn a_project_component_remaps_its_references_across_the_assembly_boundary() {
    let (_library, registry, _) = load_sandbox();
    let sentry = type_uuid_named(&registry, "sandbox::sentry::ComponentSentry");
    let default = registry.trait_meta::<ReflectDefault>(sentry).unwrap();
    let component = registry.trait_meta::<ReflectComponent>(sentry).unwrap();
    let prototype = default.default();
    let prototype = component.get(prototype.as_ref()).unwrap();

    let (old, new) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    let remap: IdRemap = [(old, new)].into_iter().collect();
    let mut data = prototype.serialize().expect("the sentry serializes");
    data["target"] = serde_json::json!(old.to_string());

    let instance = prototype
        .deserialize_remapped(&data, &remap)
        .expect("the sentry deserializes");

    let Some(TypeInfo::Struct(info)) = registry.type_info_by_id(sentry) else {
        panic!("the sentry is a struct");
    };
    let target = info
        .field("target")
        .unwrap()
        .get::<GameObjectRef>(instance.as_ref())
        .expect("the target field reads as a GameObjectRef");
    assert_eq!(target.id(), new);
}

/// The sandbox's `plugin_main` registers the fog of war component and the
/// pass that draws it. The editor's engine adds the component to a scene,
/// resolves it into its post-process settings and hands them to the pass,
/// which finds the component by its `TypeId`. The tank HUD's update, also
/// the assembly's, gives the component the sight that turns the pass on.
#[test]
fn a_project_effect_and_its_pass_meet_in_the_editors_settings() {
    use calyx_engine::component::{ComponentGlobalPostProcessVolume, PostProcessSettings};
    use calyx_engine::render::postprocess::{PostProcessPassRegistration, PostProcessStage};
    use calyx_engine::test_support::{HeadlessSceneRunner, TestAssets};

    let library = unsafe { Library::new(sandbox_assembly()) }.expect("the sandbox assembly loads");
    let plugin_main: PluginMain = unsafe { *library.get::<PluginMain>(b"plugin_main\0").unwrap() };
    let assets = TestAssets::game();
    let registries = assets.registries();
    registries.reload_types(|types| {
        plugin::register_plugin(types, |types| plugin_main(types));
    });
    let fog = type_uuid_named(
        &registries.types(),
        "sandbox::vision::fog_of_war::ComponentFogOfWar",
    );
    let hud = type_uuid_named(&registries.types(), "sandbox::hud::ComponentTankHud");
    let factory = {
        let types = registries.types();
        let [factory] = types.post_process_passes()[..] else {
            panic!("the sandbox registers one post-process pass");
        };
        factory
    };
    let pass = factory(&registries).expect("the fog of war pass builds");
    assert_eq!(pass.name(), "fog_of_war");
    assert_eq!(pass.stage(), PostProcessStage::Ldr);

    let mut scene = registries.scene();
    let volume = scene.create(None, None);
    scene.add_component(volume, ComponentGlobalPostProcessVolume::default());
    scene.bind_component_dyn(volume, fog);
    let player = scene.create(None, None);
    scene.bind_component_dyn(player, hud);
    let mut runner = HeadlessSceneRunner::from_scene(scene);
    let settings = |scene: &calyx_engine::scene::Scene| {
        PostProcessSettings::resolve(scene, &Default::default())
    };
    assert!(
        !pass.enabled(&settings(runner.scene())),
        "without a sight the pass is off"
    );

    runner.step();

    assert!(pass.enabled(&settings(runner.scene())));
}

/// Project code that loads an uncached asset runs the assembly's copy of the
/// asset cache on the calling thread. That thread may end after the editor
/// unloads the assembly, as the editor's main thread does at shutdown, and
/// ending it must not run any code of the unloaded assembly.
#[test]
fn a_thread_that_loaded_an_asset_through_the_assembly_ends_after_it_unloads() {
    use calyx_engine::assets::material::Material;
    use calyx_engine::assets::AssetRef;
    use calyx_engine::terrain::ComponentTerrain;
    use calyx_engine::test_support::{HeadlessSceneRunner, TestAssets};
    use std::sync::mpsc;

    let library = unsafe { Library::new(sandbox_assembly()) }.expect("the sandbox assembly loads");
    let plugin_main: PluginMain = unsafe { *library.get::<PluginMain>(b"plugin_main\0").unwrap() };
    let assets = TestAssets::engine();
    let registries = assets.registries();
    registries.reload_types(|types| {
        plugin::register_plugin(types, |types| plugin_main(types));
    });
    let track_marks = type_uuid_named(
        &registries.types(),
        "sandbox::track_marks::ComponentTrackMarks",
    );
    // The engine's default material, which nothing has loaded yet.
    let material = uuid::Uuid::parse_str("c35634f8-fdee-c217-bc6b-22ab01eac817").unwrap();

    let (loaded, wait_loaded) = mpsc::channel();
    let (unloaded, wait_unloaded) = mpsc::channel::<()>();
    let thread = std::thread::spawn(move || {
        let mut scene = registries.scene();
        let terrain = scene.create(None, None);
        scene.add_component(
            terrain,
            ComponentTerrain {
                material: AssetRef::<Material>::from_id(material),
                ..Default::default()
            },
        );
        scene.bind_component_dyn(terrain, track_marks);
        // The track marks' first update, in the assembly's code, loads the
        // terrain's material.
        let mut runner = HeadlessSceneRunner::from_scene(scene);
        runner.step();
        let cached = registries
            .assets()
            .loaded_by_id::<Material>(material)
            .is_some();
        // Everything that holds the assembly's code goes before the unload.
        drop(runner);
        drop(registries);
        loaded.send(cached).unwrap();
        wait_unloaded.recv().unwrap();
    });

    let cached = wait_loaded.recv().expect("the thread loads the asset");
    drop(library);
    unloaded.send(()).unwrap();
    thread.join().expect("the thread ends");
    assert!(cached, "the assembly's code loaded the material");
}
