use crate::reflect_ui::type_inspector::{
    InspectorContext, InspectorResponse, ReflectTypeInspector, TypeInspector,
};
use calyx_engine::math::Color;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::type_uuids;
use calyx_engine::utils::TypeUuid;
use egui::color_picker::Alpha;
use egui::{Color32, Ui};
use uuid::Uuid;

#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, TypeInspector)]
pub struct ColorInspector;

impl TypeInspector for ColorInspector {
    fn target_type_uuids(&self) -> Vec<Uuid> {
        type_uuids!(Color)
    }

    fn show_inspector(
        &self,
        ui: &mut Ui,
        _ctx: &InspectorContext,
        instance: &mut dyn Reflect,
    ) -> InspectorResponse {
        let Some(color) = instance.downcast_mut::<Color>() else {
            return InspectorResponse::NONE;
        };
        let mut picked = to_egui(*color);
        let response = ui
            .horizontal(|ui| {
                egui::color_picker::color_edit_button_srgba(ui, &mut picked, Alpha::OnlyBlend)
                    .into()
            })
            .inner;
        *color = from_egui(picked);
        response
    }
}

/// The egui colour of `color`, which holds the same premultiplied sRGB bytes.
fn to_egui(color: Color) -> Color32 {
    let [r, g, b, a] = color.to_array();
    Color32::from_rgba_premultiplied(r, g, b, a)
}

/// The engine colour of an egui colour.
fn from_egui(color: Color32) -> Color {
    let [r, g, b, a] = color.to_array();
    Color::from_rgba_premultiplied(r, g, b, a)
}
