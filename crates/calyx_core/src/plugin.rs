//! The handoff between a host (the editor or the standalone player) and a
//! project assembly's `plugin_main`: which engine build the assembly
//! registered its types through, and the host's logger, which the assembly's
//! own copy of `log` needs. See `docs/design/project/project-assembly.md`.

use crate::reflect::type_registry::TypeRegistry;
use inventory::collect;
use std::any::TypeId;

/// Inventory entry with which `calyx_engine` names its build: the `TypeId` of
/// a type of its own. A `TypeId` of this crate cannot tell two engine builds
/// apart, since both may link one build of this crate.
pub struct EngineBuildId(pub TypeId);
collect!(EngineBuildId);

/// The engine build linked into this binary: the host's in the host, the
/// plugin's in a plugin assembly, since each has its own inventory.
fn linked_engine() -> Option<TypeId> {
    inventory::iter::<EngineBuildId>()
        .next()
        .map(|build| build.0)
}

/// A project assembly's exported entry point, which registers the project's
/// types by calling [`TypeRegistry::register_crate`] with its crate name.
pub type PluginMain = extern "C" fn(&mut TypeRegistry);

/// The engine build a plugin assembly links, as seen from the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginEngineBuild {
    /// The host's engine build: engine types share their `TypeId`s.
    Same,
    /// Another engine build: every engine type has another `TypeId` there, so
    /// the engine components the plugin reads, writes or adds are not the
    /// host's.
    Other,
    /// The plugin never ran [`TypeRegistry::register_crate`], either because
    /// it predates this check or registers its types another way.
    Unknown,
}

/// A logger and the most verbose level it accepts, handed from the host to a
/// plugin assembly.
#[derive(Clone, Copy)]
pub struct HostLogger {
    /// The host's installed logger.
    pub logger: &'static dyn log::Log,
    /// The host's maximum log level.
    pub max_level: log::LevelFilter,
}

impl HostLogger {
    /// The logger and level installed in this binary's copy of `log`.
    fn current() -> Self {
        Self {
            logger: log::logger(),
            max_level: log::max_level(),
        }
    }

    /// Installs this logger in this binary's copy of `log`, unless it is the
    /// one already installed there, as it is in the host, or another logger
    /// already is.
    fn install(self) {
        let current = log::logger() as *const dyn log::Log;
        if std::ptr::addr_eq(self.logger as *const dyn log::Log, current) {
            return;
        }
        if log::set_logger(self.logger).is_ok() {
            log::set_max_level(self.max_level);
        }
    }
}

/// What a [`TypeRegistry`] carries across the assembly boundary during one
/// plugin load: the host's logger in, and the engine build the plugin
/// registered through out.
#[derive(Default)]
pub struct PluginHandoff {
    /// The engine build linked into the binary that ran the latest
    /// [`TypeRegistry::register_crate`].
    registering_engine: Option<TypeId>,
    /// The host's logger, recorded when the plugin load began.
    host_logger: Option<HostLogger>,
}

impl PluginHandoff {
    /// Starts a plugin load from the host: forgets the previous plugin's
    /// engine build and records the host's logger.
    pub(crate) fn begin(&mut self) {
        self.registering_engine = None;
        self.host_logger = Some(HostLogger::current());
    }

    /// Runs in the plugin's engine build, from
    /// [`TypeRegistry::register_crate`]: records that build and installs the
    /// host's logger there, so the plugin's log records reach the host's log.
    pub(crate) fn plugin_registering(&mut self) {
        self.registering_engine = linked_engine();
        if let Some(logger) = self.host_logger {
            logger.install();
        }
    }

    /// Which engine build the plugin loaded since the load began registered
    /// its types through.
    pub fn engine_build(&self) -> PluginEngineBuild {
        match self.registering_engine {
            None => PluginEngineBuild::Unknown,
            engine if engine == linked_engine() => PluginEngineBuild::Same,
            Some(_) => PluginEngineBuild::Other,
        }
    }
}

/// Registers a plugin's types into `types` as a new registration pass, with
/// the host's logger handed over, and returns the engine build the plugin
/// registered through.
///
/// Types registered by earlier plugin passes may then be replaced by
/// differently named types with the same UUID.
pub fn register_plugin(
    types: &mut TypeRegistry,
    plugin_main: impl FnOnce(&mut TypeRegistry),
) -> PluginEngineBuild {
    types.begin_plugin_load();
    plugin_main(types);
    types.plugin.engine_build()
}

#[cfg(test)]
mod tests;
