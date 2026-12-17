//! Loading a shadow copy of the project assembly and registering its types.

use std::collections::HashSet;
use std::path::Path;

use calyx_engine::plugin::{self, PluginEngineBuild, PluginMain};
use calyx_engine::reflect::type_registry::TypeRegistry;
use calyx_engine::reflect::TypeInfo;
use libloading::Library;

use super::shadow_copy::is_runtime_library;

/// A loaded project assembly and the dependencies preloaded for it.
///
/// Fields drop in declaration order, so the assembly unloads before the
/// dependencies it links against.
pub(super) struct LoadedAssembly {
    _lib: Library,
    _dependencies: Option<PreloadedAssemblyDependencies>,
}

impl LoadedAssembly {
    /// Loads the shadow copy at `target`, with the libraries beside it, and
    /// finds its `plugin_main`.
    ///
    /// # Safety
    ///
    /// Loading a library runs its initialisation code, and `plugin_main` must
    /// have the [`PluginMain`] signature.
    pub(super) unsafe fn open(target: &Path) -> Result<(Self, PluginMain), String> {
        let dependencies =
            match PreloadedAssemblyDependencies::load(target.parent(), target.file_name()) {
                Ok(dependencies) => Some(dependencies),
                Err(err) => {
                    log::warn!(
                        "Failed to preload assembly dependencies for {}: {err}",
                        target.display()
                    );
                    None
                }
            };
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
        let lib = Library::new(target)
            .map_err(|err| format!("Failed to load project assembly: {err}"))?;
        let plugin_main: PluginMain = *lib.get::<PluginMain>(b"plugin_main\0").map_err(|err| {
            format!(
                "Project assembly {} is missing plugin_main: {err}",
                target.display()
            )
        })?;
        Ok((
            Self {
                _lib: lib,
                _dependencies: dependencies,
            },
            plugin_main,
        ))
    }

    /// The running process in place of a project assembly, for tests that
    /// need the assemblies loaded without building one.
    #[cfg(test)]
    pub(super) fn this_process() -> Self {
        #[cfg(windows)]
        let lib = libloading::os::windows::Library::this()
            .expect("the running process has a module handle")
            .into();
        #[cfg(unix)]
        let lib = libloading::os::unix::Library::this().into();
        Self {
            _lib: lib,
            _dependencies: None,
        }
    }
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

struct PreloadedAssemblyDependencies {
    #[allow(dead_code)]
    libs: Vec<AssemblyDependency>,
}

impl PreloadedAssemblyDependencies {
    unsafe fn load(
        path: Option<&Path>,
        assembly_file_name: Option<&std::ffi::OsStr>,
    ) -> std::io::Result<Self> {
        let Some(path) = path else {
            return Ok(Self { libs: Vec::new() });
        };
        let mut libs = Vec::new();
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            let dependency = entry.path();
            if dependency.file_name() == assembly_file_name {
                continue;
            }
            if is_runtime_library(&dependency) {
                libs.push(AssemblyDependency::load(&dependency)?);
            }
        }
        Ok(Self { libs })
    }
}

struct AssemblyDependency {
    #[allow(dead_code)]
    lib: Library,
}

impl AssemblyDependency {
    unsafe fn load(path: &Path) -> std::io::Result<Self> {
        Library::new(path)
            .map(|lib| Self { lib })
            .map_err(std::io::Error::other)
    }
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
