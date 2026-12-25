use calyx_engine::reflect::ReflectGenericInt;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::type_uuids;
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::reflect_ui::inspector_ui::{InspectorUi, Number};
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::{InspectorContext, ReflectTypeInspector, TypeInspector};

/// Shows a whole number with the `min`, `max` and `speed` attributes of its field.
#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, TypeInspector)]
pub struct IntegerInspector;

impl TypeInspector for IntegerInspector {
    fn target_type_uuids(&self) -> Vec<Uuid> {
        type_uuids!(u8, u16, u32, u64, u128, usize, i8, i16, i32, i64, i128, isize)
    }

    fn show(&self, ui: &mut InspectorUi, ctx: &InspectorContext, value: &mut Slot) {
        let types = ctx.assets.types();
        let Some(access) = types.trait_meta::<ReflectGenericInt>(value.get().uuid()) else {
            return;
        };
        let Some(integer) = access.get(value.get()) else {
            return;
        };
        let mut number = Number::of_field(ctx.field(), 1.0);
        number.whole = true;
        // A number that its type cannot hold would turn into another one.
        let (least, most) = limits(value.get().uuid());
        number.min = number.min.max(least);
        number.max = number.max.min(most);
        let Some(changed) = ui.number(integer.as_i64() as f64, number) else {
            return;
        };
        if let Some(integer) = value.edited().and_then(|value| access.get_mut(value)) {
            integer.set_from_i64(changed as i64);
        }
    }
}

/// The least and the largest number of an integer type. The larger types have those of
/// `i64`, through which the inspector writes them.
fn limits(type_uuid: Uuid) -> (f64, f64) {
    let limits: [(Uuid, i64, i64); 9] = [
        (u8::type_uuid(), 0, u8::MAX.into()),
        (u16::type_uuid(), 0, u16::MAX.into()),
        (u32::type_uuid(), 0, u32::MAX.into()),
        (u64::type_uuid(), 0, i64::MAX),
        (u128::type_uuid(), 0, i64::MAX),
        (usize::type_uuid(), 0, i64::MAX),
        (i8::type_uuid(), i8::MIN.into(), i8::MAX.into()),
        (i16::type_uuid(), i16::MIN.into(), i16::MAX.into()),
        (i32::type_uuid(), i32::MIN.into(), i32::MAX.into()),
    ];
    let found = limits.iter().find(|(uuid, ..)| *uuid == type_uuid);
    let (_, least, most) = found.copied().unwrap_or((type_uuid, i64::MIN, i64::MAX));
    (least as f64, most as f64)
}
