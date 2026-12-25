//! Editing materials: the variables of their shader.

use calyx_engine::assets::material::{
    Material, MaterialTexture, ShaderVariable, ShaderVariableValue,
};
use calyx_engine::assets::texture::Texture;
use calyx_engine::assets::{AssetAccess, AssetMeta, AssetRegistry};
use calyx_engine::math::Color;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::render::ShaderEnum;
use calyx_engine::ui::{ListOption, UiColor};
use calyx_engine::utils::TypeUuid;
use nalgebra::SVector;
use uuid::Uuid;

use crate::reflect_ui::asset_inspector::{
    AssetInspector, AssetInspectorContext, ReflectAssetInspector,
};
use crate::reflect_ui::inspector_ui::{InspectorUi, Number, Picker};

/// The room for the source of a texture and the texture.
const TEXTURE_WIDTH: f32 = 210.0;
/// How much a number changes for each point of a drag.
const STEP: f64 = 0.1;

/// Edits the variables of a [`Material`]. An edit applies to the loaded material and is
/// written to its file soon after.
#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, AssetInspector)]
pub struct MaterialInspector;

impl AssetInspector for MaterialInspector {
    fn target_type_uuid(&self) -> Uuid {
        Material::type_uuid()
    }

    fn show(&self, ui: &mut InspectorUi, ctx: &AssetInspectorContext) {
        let registries = &ctx.game.registries;
        let assets = registries.assets();
        let Ok(material) = assets.load_by_id::<Material>(ctx.asset_id) else {
            return;
        };
        let mut material = material.write();
        let enums = material
            .shader
            .get_ref(registries)
            .map(|shader| shader.read().enums().to_vec())
            .unwrap_or_default();
        for variable in material.variables.iter_mut() {
            Self::show_variable(ui, assets, &enums, variable);
        }
    }

    fn saves_edits(&self) -> bool {
        true
    }
}

impl MaterialInspector {
    fn show_variable(
        ui: &mut InspectorUi,
        assets: &AssetRegistry,
        enums: &[ShaderEnum],
        variable: &mut ShaderVariable,
    ) {
        if matches!(variable.value, ShaderVariableValue::Sampler) {
            return;
        }
        let (group, binding) = (variable.group, variable.binding);
        let key = format!("{group}.{binding}.{}", variable.offset.unwrap_or_default());
        let shader_enum = enums
            .iter()
            .find(|declared| variable.type_name.as_ref() == Some(&declared.name));
        let value = &mut variable.value;
        ui.value(&key, &variable.name, |ui| {
            ui.row(|ui| match value {
                ShaderVariableValue::Bool(on) => ui.toggle(on),
                ShaderVariableValue::Color(color) => {
                    if let Some(picked) = ui.pick_color(to_ui(*color)) {
                        *color = from_ui(picked);
                    }
                }
                ShaderVariableValue::Int(int) => {
                    let limits = (f64::from(i32::MIN), f64::from(i32::MAX));
                    if let Some(number) = whole(ui, f64::from(*int), limits) {
                        *int = number as i32;
                    }
                }
                ShaderVariableValue::Uint(uint) => match shader_enum {
                    Some(shader_enum) => show_enum(ui, shader_enum, uint),
                    None => {
                        let limits = (0.0, f64::from(u32::MAX));
                        if let Some(number) = whole(ui, f64::from(*uint), limits) {
                            *uint = number as u32;
                        }
                    }
                },
                ShaderVariableValue::Float(float) => ui.float(float, Number::step(STEP)),
                ShaderVariableValue::Vec2(parts) => vector(ui, parts),
                ShaderVariableValue::Vec3(parts) => vector(ui, parts),
                ShaderVariableValue::Vec4(parts) => vector(ui, parts),
                ShaderVariableValue::Texture2D(texture) => show_texture(ui, assets, texture),
                _ => {}
            });
        });
    }
}

fn whole(ui: &mut InspectorUi, value: f64, (min, max): (f64, f64)) -> Option<f64> {
    let whole = Number {
        whole: true,
        ..Number::step(1.0).range(min, max)
    };
    ui.number(value, whole)
}

fn vector<const N: usize>(ui: &mut InspectorUi, parts: &mut [f32; N]) {
    let mut vector = SVector::from(*parts);
    if ui.vector(&mut vector, Number::step(STEP)) {
        *parts = vector.into();
    }
}

/// A list of the variants of `shader_enum` for `value`, which may hold a
/// number that is none of them.
fn show_enum(ui: &mut InspectorUi, shader_enum: &ShaderEnum, value: &mut u32) {
    let variant = shader_enum.variants.get(*value as usize);
    let picker = Picker {
        label: variant.cloned().unwrap_or_else(|| value.to_string()),
        chosen: vec![value.to_string()],
        ..Default::default()
    };
    let picked = ui.pick(picker, |_| {
        let variants = shader_enum.variants.iter().enumerate();
        variants
            .map(|(index, name)| ListOption::new(index.to_string(), name.as_str()))
            .collect()
    });
    let picked = picked.and_then(|picked| picked.parse().ok());
    if let Some(picked) = picked.filter(|picked| picked != value) {
        *value = picked;
        ui.report_change();
    }
}

/// Where a texture comes from, and the asset or the color of it.
fn show_texture(ui: &mut InspectorUi, assets: &AssetRegistry, texture: &mut MaterialTexture) {
    ui.needs(TEXTURE_WIDTH);
    let source = usize::from(matches!(texture, MaterialTexture::Asset(_)));
    let mut picked = None;
    ui.kind(|ui| {
        picked = ui.value("source", "", |ui| ui.choice(source, &["Color", "Texture"]));
    });
    match texture {
        MaterialTexture::Asset(asset) => ui.value("asset", "", |ui| {
            let is_offered = |meta: &AssetMeta| is_texture_2d(assets, meta);
            if ui.asset_where(asset.id_mut(), Texture::type_uuid(), assets, is_offered) {
                asset.clear_cache();
            }
        }),
        // Each new color makes a texture.
        MaterialTexture::Color(color) => ui.value("color", "", |ui| {
            if let Some(picked) = ui.pick_color_at_end(to_ui(*color)) {
                *color = from_ui(picked);
                ui.report_change();
            }
        }),
    }
    if let Some(source) = picked {
        *texture = match source {
            0 => MaterialTexture::Color([1.0; 4]),
            _ => MaterialTexture::Asset(Default::default()),
        };
        ui.report_change();
    }
}

/// Whether `asset` is a plain 2D texture, without loading it. The importer
/// makes nothing else of an image file, so a texture with a file is one.
fn is_texture_2d(assets: &AssetRegistry, asset: &AssetMeta) -> bool {
    asset.path.is_some()
        || assets
            .loaded_by_id::<Texture>(asset.id)
            .is_some_and(|texture| texture.read().is_2d())
}

/// The linear `color` of a material as a color of the UI.
fn to_ui([r, g, b, a]: [f32; 4]) -> UiColor {
    let [r, g, b, _] = Color::from_linear([r, g, b, 1.0]).to_unmultiplied();
    UiColor::rgba(r, g, b, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn from_ui(UiColor { r, g, b, a }: UiColor) -> [f32; 4] {
    let [r, g, b, _] = Color::from_rgba_unmultiplied(r, g, b, 255).to_linear();
    [r, g, b, f32::from(a) / 255.0]
}

#[cfg(test)]
mod tests;
