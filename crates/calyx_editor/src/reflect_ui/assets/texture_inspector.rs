use calyx_engine::assets::texture::Texture;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::reflect_ui::asset_inspector::{
    AssetInspector, AssetInspectorContext, ReflectAssetInspector,
};
use crate::reflect_ui::inspector_ui::InspectorUi;

/// Sets whether the [`Texture`] of an image file repeats. The choice is written to its
/// `.meta` at once.
#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, AssetInspector)]
pub struct TextureInspector;

impl AssetInspector for TextureInspector {
    fn target_type_uuid(&self) -> Uuid {
        Texture::type_uuid()
    }

    fn show(&self, ui: &mut InspectorUi, ctx: &AssetInspectorContext) {
        let assets = ctx.game.registries.assets();
        let Some(meta) = assets.asset_meta_from_id(ctx.asset_id) else {
            return;
        };
        if meta.path.is_none() {
            ui.note("Its model sets whether it repeats");
            return;
        }
        let mut repeat = meta.repeat;
        ui.value("wrap", "Wrap", |ui| {
            ui.row(|ui| ui.one_of(&mut repeat, [(false, "Clamp"), (true, "Repeat")]));
        });
        if repeat != meta.repeat {
            if let Err(error) = assets.set_texture_repeat(ctx.asset_id, repeat) {
                log::warn!("Failed to set whether {} repeats: {error}", meta.name);
            }
        }
    }
}
