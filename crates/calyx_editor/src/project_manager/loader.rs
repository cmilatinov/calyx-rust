//! Loading a shadow copy of the project assembly and registering its types.

use std::collections::HashSet;
use std::mem::ManuallyDrop;
use std::path::Path;

use calyx_engine::plugin::{self, PluginEngineBuild, PluginMain};
use calyx_engine::reflect::type_registry::TypeRegistry;
use calyx_engine::reflect::TypeInfo;
use libloading::Library;

use super::shadow_copy::is_runtime_library;

/// Loads the shadow copy at `target`, with the libraries beside it, and finds
/// its `plugin_main`.
///
/// Nothing unloads them. A thread that ran code of the assembly may have
/// registered the destructor of a thread-local there, and it runs that
/// destructor when it ends, which can be after a reload or while the editor
/// exits.
///
/// # Safety
///
/// Loading a library runs its initialisation code, and `plugin_main` must
/// have the [`PluginMain`] signature.
pub(super) unsafe fn load_assembly(target: &Path) -> Result<PluginMain, String> {
    if let Err(err) = load_dependencies(target) {
        log::warn!(
            "Failed to preload assembly dependencies for {}: {err}",
            target.display()
        );
    }
    let _assembly_load_path = match AssemblyLoadPath::push(target.parent()) {
        Ok(path) => Some(path),
        Err(err) => {
            log::warn!(
                "Failed to add assembly directory for {}: {err}",
                target.display()
            );
            None
        }
    };
    let library =
        load_forever(target).map_err(|err| format!("Failed to load project assembly: {err}"))?;
    let plugin_main = library.get::<PluginMain>(b"plugin_main\0").map_err(|err| {
        format!(
            "Project assembly {} is missing plugin_main: {err}",
            target.display()
        )
    })?;
    Ok(*plugin_main)
}

/// Loads the library at `path` until the process ends.
unsafe fn load_forever(path: &Path) -> Result<ManuallyDrop<Library>, libloading::Error> {
    Library::new(path).map(ManuallyDrop::new)
}

/// Registers the types `plugin_main` of the assembly at `target` declares
/// into `registry`, and logs what it added and whether the assembly links
/// the editor's engine build.
pub(super) fn register_types(
    registry: &mut TypeRegistry,
    plugin_main: PluginMain,
    target: &Path,
    project_name: &str,
) {
    let before = registry.types.keys().copied().collect::<HashSet<_>>();
    match plugin::register_plugin(registry, |types| plugin_main(types)) {
        PluginEngineBuild::Same => {}
        PluginEngineBuild::Other => log::error!(
            "Project assembly {} links another engine build than the editor, \
             so the engine components its code reads, writes or adds are not \
             the editor's. Cargo resolved engine's dependencies differently \
             for the project than for the editor; pin the editor's features \
             in crates/calyx_engine_feature_pins/Cargo.toml.",
            target.display()
        ),
        PluginEngineBuild::Unknown => log::warn!(
            "Project assembly {} did not report which engine build it links: \
             it predates that check or does not call register_crate. If it \
             links another engine build, the engine components its code reads, \
             writes or adds are not the editor's; rebuild it.",
            target.display()
        ),
    }
    let mut registered_count = 0usize;
    for (id, registration) in registry.types.iter().filter(|(id, _)| !before.contains(id)) {
        registered_count += 1;
        let (kind, type_name, details) = type_registration_summary(&registration.type_info);
        log::trace!(
            "Registered project type uuid={} crate={} module={} type={} kind={} traits={} {}",
            id,
            crate_name(type_name),
            module_path(type_name),
            type_name,
            kind,
            registration.trait_meta.len(),
            details
        );
    }
    log::info!("Loaded {registered_count} project type registrations from crate {project_name}");
}

/// Loads the libraries beside the assembly at `target`.
unsafe fn load_dependencies(target: &Path) -> std::io::Result<()> {
    let Some(folder) = target.parent() else {
        return Ok(());
    };
    for entry in std::fs::read_dir(folder)? {
        let dependency = entry?.path();
        if dependency.file_name() != target.file_name() && is_runtime_library(&dependency) {
            load_forever(&dependency).map_err(std::io::Error::other)?;
        }
    }
    Ok(())
}

struct AssemblyLoadPath;

impl AssemblyLoadPath {
    fn push(path: Option<&Path>) -> std::io::Result<Self> {
        set_dll_directory(path)?;
        Ok(Self)
    }
}

impl Drop for AssemblyLoadPath {
    fn drop(&mut self) {
        if let Err(err) = set_dll_directory(None) {
            log::warn!("Failed to reset assembly DLL search path: {err}");
        }
    }
}

#[cfg(windows)]
fn set_dll_directory(path: Option<&Path>) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    extern "system" {
        fn SetDllDirectoryW(lp_path_name: *const u16) -> i32;
    }

    let wide_path;
    let path_ptr = if let Some(path) = path {
        wide_path = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        wide_path.as_ptr()
    } else {
        std::ptr::null()
    };

    let result = unsafe { SetDllDirectoryW(path_ptr) };
    if result == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn set_dll_directory(_path: Option<&Path>) -> std::io::Result<()> {
    Ok(())
}

fn type_registration_summary(type_info: &TypeInfo) -> (&'static str, &'static str, String) {
    match type_info {
        TypeInfo::Struct(info) => (
            "struct",
            info.type_name,
            format!("fields={}", info.fields.len()),
        ),
        TypeInfo::Enum(info) => (
            "enum",
            info.type_name,
            format!("variants={}", info.variants.len()),
        ),
        TypeInfo::List(info) => (
            "list",
            info.type_name,
            format!(
                "element_type={} element_uuid={}",
                info.element.type_name, info.element.type_uuid
            ),
        ),
        TypeInfo::Option(info) => (
            "option",
            info.type_name,
            format!(
                "value_type={} value_uuid={}",
                info.value.type_name, info.value.type_uuid
            ),
        ),
        TypeInfo::Map(info) => (
            "map",
            info.type_name,
            format!(
                "key_type={} key_uuid={} value_type={} value_uuid={}",
                info.key.type_name, info.key.type_uuid, info.value.type_name, info.value.type_uuid
            ),
        ),
        TypeInfo::None => ("unknown", "<unknown>", "metadata=none".to_string()),
    }
}

fn crate_name(type_name: &str) -> &str {
    type_name.split("::").next().unwrap_or(type_name)
}

fn module_path(type_name: &str) -> &str {
    type_name.rsplit_once("::").map_or("", |(module, _)| module)
}
