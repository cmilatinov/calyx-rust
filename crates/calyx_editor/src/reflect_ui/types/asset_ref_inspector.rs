use calyx_engine::assets::animation::Animation;
use calyx_engine::assets::animation_graph::AnimationGraph;
use calyx_engine::assets::audio_clip::AudioClip;
use calyx_engine::assets::material::Material;
use calyx_engine::assets::mesh::Mesh;
use calyx_engine::assets::post_process_profile::PostProcessProfile;
use calyx_engine::assets::skybox::Skybox;
use calyx_engine::assets::texture::Texture;
use calyx_engine::assets::{AssetRef, ReflectAssetAccess};
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::render::Shader;
use calyx_engine::scene::Prefab;
use calyx_engine::type_uuids;
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::reflect_ui::inspector_ui::InspectorUi;
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::{InspectorContext, ReflectTypeInspector, TypeInspector};

#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, TypeInspector)]
pub struct AssetRefInspector;

impl TypeInspector for AssetRefInspector {
    fn target_type_uuids(&self) -> Vec<Uuid> {
        type_uuids!(
            AssetRef<Mesh>,
            AssetRef<Shader>,
            AssetRef<Texture>,
            AssetRef<Material>,
            AssetRef<Skybox>,
            AssetRef<Animation>,
            AssetRef<AnimationGraph>,
            AssetRef<AudioClip>,
            AssetRef<Prefab>,
            AssetRef<PostProcessProfile>
        )
    }

    fn show(&self, ui: &mut InspectorUi, ctx: &InspectorContext, value: &mut Slot) {
        let types = ctx.assets.types();
        let Some(access) = types.trait_meta::<ReflectAssetAccess>(value.get().uuid()) else {
            return;
        };
        let Some(asset) = access.get(value.get()) else {
            return;
        };
        let (mut id, type_uuid) = (asset.id(), asset.asset_type_uuid());
        if !ui.asset(&mut id, type_uuid, ctx.assets.assets()) {
            return;
        }
        if let Some(asset) = value.edited().and_then(|value| access.get_mut(value)) {
            *asset.id_mut() = id;
            asset.clear_cache();
        }
    }
}
