//! [`Registries`]: the render context and the asset, type and component
//! registries that scenes, assets and the editor read, as one value.

use crate::assets::AssetRegistry;
use crate::component::ComponentTypeRegistry;
use crate::error::BoxedError;
use crate::reflect::type_registry::TypeRegistry;
use crate::render::RenderContext;
use crate::scene::Scene;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

/// The render context and the asset, type and component registries.
///
/// Cloning it is cheap, and every clone reads the same registries. The type
/// and component registries are published together as one
/// [`TypeRegistries`] value: [`Self::reload_types`] replaces the pair, and a
/// reader keeps the pair it loaded for as long as it holds the
/// [`RegistryHandle`]. The lock is held only to clone or replace the `Arc`,
/// never while a registry is read, so readers never hold it across a call.
#[derive(Clone)]
pub struct Registries {
    render_context: Arc<RenderContext>,
    assets: Arc<AssetRegistry>,
    types: TypeRegistriesSlot,
}

/// The shared, replaceable [`TypeRegistries`] pair.
pub(crate) type TypeRegistriesSlot = Arc<RwLock<Arc<TypeRegistries>>>;

impl Registries {
    /// Builds the registries for a project rooted at `project_path`, with the
    /// types linked into this binary.
    pub fn new(
        cc: &eframe::CreationContext,
        project_path: impl Into<PathBuf>,
    ) -> Result<Self, BoxedError> {
        let project_path = project_path.into();
        log::info!("Creating registries for {}", project_path.display());
        let render_context = Arc::new(RenderContext::from_eframe(cc));
        let types = Self::host_types();
        let assets = AssetRegistry::new(project_path, render_context, types)?;
        Ok(assets.registries())
    }

    /// A type registry slot holding the types linked into this binary.
    pub(crate) fn host_types() -> TypeRegistriesSlot {
        Arc::new(RwLock::new(Arc::new(TypeRegistries::new(
            TypeRegistry::new(),
        ))))
    }

    /// Assembles registries from their parts; the asset registry builds them
    /// this way from itself.
    pub(crate) fn from_parts(
        render_context: Arc<RenderContext>,
        assets: Arc<AssetRegistry>,
        types: TypeRegistriesSlot,
    ) -> Self {
        Self {
            render_context,
            assets,
            types,
        }
    }

    /// The render context GPU-backed assets load through.
    pub fn render_context(&self) -> &Arc<RenderContext> {
        &self.render_context
    }

    /// The asset registry.
    pub fn assets(&self) -> &AssetRegistry {
        &self.assets
    }

    /// The shared asset registry, for a holder that keeps it.
    pub fn asset_registry(&self) -> &Arc<AssetRegistry> {
        &self.assets
    }

    /// The type and component registries as currently published.
    pub fn type_registries(&self) -> Arc<TypeRegistries> {
        self.types
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// The reflection type registry as currently published.
    pub fn types(&self) -> RegistryHandle<TypeRegistry> {
        RegistryHandle::new(self.type_registries(), |registries| &registries.types)
    }

    /// The component type registry as currently published.
    pub fn components(&self) -> RegistryHandle<ComponentTypeRegistry> {
        RegistryHandle::new(self.type_registries(), |registries| &registries.components)
    }

    /// Reloads the type and component registries together: builds a type
    /// registry of the types linked into this binary, continuing the current
    /// one's registration passes, lets `register` add to it (a project
    /// assembly's types, through [`crate::plugin::register_plugin`]), builds
    /// the component registry from it and publishes both at once.
    ///
    /// Returns once no reader holds the pair it replaced, which is then
    /// dropped: a plugin's registrations hold code in its assembly, so the
    /// host reloads before it unloads that assembly. A caller must not hold a
    /// [`RegistryHandle`] across this call.
    pub fn reload_types(&self, register: impl FnOnce(&mut TypeRegistry)) {
        let mut types = self.type_registries().types.next_pass();
        register(&mut types);
        let next = Arc::new(TypeRegistries::new(types));
        let previous = std::mem::replace(
            &mut *self
                .types
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            next,
        );
        drop_when_unused(previous);
    }

    /// Creates an empty scene bound to these registries.
    pub fn scene(&self) -> Scene {
        Scene::new(self.clone())
    }
}

/// Waits until `value` is its last reference, then drops it.
fn drop_when_unused<T>(mut value: Arc<T>) {
    loop {
        match Arc::try_unwrap(value) {
            Ok(value) => return drop(value),
            Err(shared) => {
                value = shared;
                std::thread::yield_now();
            }
        }
    }
}

/// The type registry and the component type registry built from it,
/// published together by [`Registries::reload_types`].
pub struct TypeRegistries {
    types: TypeRegistry,
    components: ComponentTypeRegistry,
}

impl TypeRegistries {
    /// Pairs `types` with the component type registry built from it.
    pub fn new(types: TypeRegistry) -> Self {
        let components = ComponentTypeRegistry::new(&types);
        Self { types, components }
    }

    /// The reflection type registry.
    pub fn types(&self) -> &TypeRegistry {
        &self.types
    }

    /// The component type registry built from [`Self::types`].
    pub fn components(&self) -> &ComponentTypeRegistry {
        &self.components
    }
}

/// One registry of a published [`TypeRegistries`] pair, which it keeps
/// alive while held.
pub struct RegistryHandle<T: 'static> {
    registries: Arc<TypeRegistries>,
    registry: fn(&TypeRegistries) -> &T,
}

impl<T: 'static> RegistryHandle<T> {
    fn new(registries: Arc<TypeRegistries>, registry: fn(&TypeRegistries) -> &T) -> Self {
        Self {
            registries,
            registry,
        }
    }
}

impl<T: 'static> Deref for RegistryHandle<T> {
    type Target = T;

    fn deref(&self) -> &T {
        (self.registry)(&self.registries)
    }
}

#[cfg(test)]
mod tests;
