use crate::assets::error::AssetError;
use crate::assets::Asset;
use crate::assets::AssetHandle;
use crate::registries::Registries;
use crate::utils::TypeUuid;

/// Error returned when a [`crate::render::SceneRenderer`] or one of its
/// sub-renderers cannot be created.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SceneRendererError {
    /// A shader, mesh or texture the renderer draws with failed to load.
    #[error("scene renderer asset `{name}` failed to load")]
    AssetLoad {
        /// Registry name or relative path of the asset.
        name: String,
        /// The registry's load error.
        #[source]
        error: AssetError,
    },
    /// A shader or built-in asset the renderer draws with does not exist.
    #[error("scene renderer asset `{name}` is missing")]
    MissingAsset {
        /// Registry name or relative path of the asset.
        name: String,
    },
}

impl SceneRendererError {
    /// Loads the asset `name` from the registry, or reports why it did not load.
    pub fn load<A: Asset + TypeUuid>(
        context: &Registries,
        name: &str,
    ) -> Result<AssetHandle<A>, Self> {
        context
            .assets()
            .load::<A>(name)
            .map_err(|error| Self::AssetLoad {
                name: name.to_string(),
                error,
            })
    }

    /// Returns a built-in asset the registry loaded, or reports why the
    /// asset `name` did not load.
    pub(super) fn builtin<T>(asset: Result<T, AssetError>, name: &str) -> Result<T, Self> {
        asset.map_err(|error| Self::AssetLoad {
            name: name.to_string(),
            error,
        })
    }
}
