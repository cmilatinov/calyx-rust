//! What a volume's light is measured from, compared to notice an edit.

use crate::assets::material::{Material, MaterialTexture, ShaderVariableValue};
use crate::assets::{AssetAccess, AssetId};
use crate::registries::Registries;
use crate::render::draw_collection::static_batch::{draw_hash, BATCHED_OBJECT_ID};
use crate::render::{DrawCollection, Light, ProbeLayout};
use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Everything the light of a volume depends on. Two equal subjects give the
/// same light.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Subject {
    layout: ProbeLayout,
    /// A hash of the fixed draws, in any order, and of their materials.
    draws: u64,
    /// The lights that do not move.
    lights: Vec<Light>,
    /// [`crate::assets::AssetRegistry::change_epoch`], which moves when a mesh
    /// or a texture loads.
    assets: u64,
}

impl Subject {
    /// The subject of a volume of `layout` in the scene `draws` was collected
    /// from.
    pub fn new(
        context: &Registries,
        draws: &DrawCollection,
        layout: ProbeLayout,
        lights: Vec<Light>,
    ) -> Self {
        let mut hash = 0u64;
        let mut materials = BTreeSet::new();
        let single = draws
            .draw_list
            .iter()
            .filter(|draw| draw.fixed && draw.object_id != BATCHED_OBJECT_ID);
        for draw in single {
            materials.insert(draw.mat_id);
            hash = hash.wrapping_add(draw_hash(
                draw.mesh_id,
                draw.mat_id,
                draw.cast_shadows,
                &draw.transform,
            ));
        }
        // An edited object leaves its batch, so a batch counts as the draws
        // it merges.
        for (key, batch) in draws.static_batches.batches() {
            materials.insert(key.material);
            hash = hash.wrapping_add(batch.content());
        }
        for id in materials {
            if let Some(material) = draws.assets.materials.get(&id) {
                hash = hash.wrapping_add(material_hash(id, &material.read()));
            }
        }
        Self {
            layout,
            draws: hash,
            lights,
            assets: context.assets().change_epoch(),
        }
    }

    pub fn layout(&self) -> ProbeLayout {
        self.layout
    }

    pub fn lights(&self) -> &[Light] {
        &self.lights
    }

    /// Whether `other` differs at most in which assets have loaded since, as
    /// the copy of a scene that Play runs does.
    pub fn looks_like(&self, other: &Self) -> bool {
        Self {
            assets: other.assets,
            ..self.clone()
        } == *other
    }
}

fn material_hash(id: AssetId, material: &Material) -> u64 {
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    material.shader.id().hash(&mut hasher);
    // The water's clock runs on in every frame.
    for variable in material.variables.iter().filter(|it| it.name != "time") {
        (variable.group, variable.binding, variable.offset).hash(&mut hasher);
        match &variable.value {
            ShaderVariableValue::Texture2D(MaterialTexture::Asset(texture)) => {
                texture.id().hash(&mut hasher)
            }
            ShaderVariableValue::Texture2D(MaterialTexture::Color(color)) => {
                color.map(f32::to_bits).hash(&mut hasher)
            }
            value => value.as_slice().hash(&mut hasher),
        }
    }
    hasher.finish()
}
