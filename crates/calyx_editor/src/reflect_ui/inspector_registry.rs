use calyx_engine::reflect::type_registry::TypeRegistry;
use calyx_engine::reflect::{Reflect, ReflectDefault, TraitMeta};
use calyx_engine::utils::TypeUuid;
use std::collections::HashMap;
use uuid::Uuid;

use super::{
    asset_inspector::{AssetInspector, ReflectAssetInspector},
    type_inspector::{ReflectTypeInspector, TypeInspector},
};

/// A default instance of every reflected type that registers `Default` and
/// the trait whose metadata is `M`, boxed as that trait by `get_boxed`, with
/// its type UUID. A type whose instance `get_boxed` refuses is skipped.
///
/// The inspector, asset-inspector and asset-opener registries are each built
/// from this list.
pub(crate) fn instantiate_reflected<M, T>(
    registry: &TypeRegistry,
    get_boxed: impl Fn(&M, Box<dyn Reflect>) -> Result<Box<T>, Box<dyn Reflect>>,
) -> Vec<(Uuid, Box<T>)>
where
    M: TraitMeta + TypeUuid,
    T: ?Sized,
{
    registry
        .all_of(vec![ReflectDefault::type_uuid(), M::type_uuid()])
        .into_iter()
        .filter_map(|type_id| {
            let meta_default = registry.trait_meta::<ReflectDefault>(type_id)?;
            let meta = registry.trait_meta::<M>(type_id)?;
            let instance = get_boxed(meta, meta_default.default()).ok()?;
            Some((type_id, instance))
        })
        .collect()
}

#[derive(Default)]
pub struct InspectorRegistry {
    type_inspectors: HashMap<Uuid, Box<dyn TypeInspector>>,
    type_association: HashMap<Uuid, Uuid>,
    asset_inspectors: HashMap<Uuid, Box<dyn AssetInspector>>,
}

impl InspectorRegistry {
    pub fn new(registry: &TypeRegistry) -> Self {
        let mut type_inspectors = HashMap::new();
        let mut type_association = HashMap::new();
        for (type_id, inspector) in instantiate_reflected(registry, ReflectTypeInspector::get_boxed)
        {
            for target_type_id in inspector.target_type_uuids() {
                type_association.insert(target_type_id, type_id);
            }
            type_inspectors.insert(type_id, inspector);
        }

        let asset_inspectors = instantiate_reflected(registry, ReflectAssetInspector::get_boxed)
            .into_iter()
            .map(|(_, inspector)| (inspector.target_type_uuid(), inspector))
            .collect();

        Self {
            type_inspectors,
            type_association,
            asset_inspectors,
        }
    }
}

impl InspectorRegistry {
    pub fn type_inspector_lookup(&self, type_uuid: Uuid) -> Option<&dyn TypeInspector> {
        self.type_association
            .get(&type_uuid)
            .and_then(|id| self.type_inspectors.get(id))
            .map(|inspector| inspector.as_ref())
            .or_else(|| {
                self.type_inspectors
                    .get(&type_uuid)
                    .map(|inspector| inspector.as_ref())
            })
    }

    pub fn asset_inspector_lookup(&self, type_id: Uuid) -> Option<&dyn AssetInspector> {
        self.asset_inspectors
            .get(&type_id)
            .map(|inspector| inspector.as_ref())
    }
}
