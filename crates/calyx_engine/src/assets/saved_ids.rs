//! The one scan for the ids that saved scenes, components and assets hold.

use serde_json::Value;
use uuid::Uuid;

/// Every UUID that a string in `saved` spells, in its order and repeated as
/// often as it is there. An asset reference is saved as such a string, but so
/// are the ids of objects and types, so a caller keeps those that name assets.
///
/// It reads what is saved because reflection does not reach the fields of enum
/// variants, such as a collider's mesh or a material's textures.
pub fn saved_ids(saved: &Value) -> Vec<Uuid> {
    let mut ids = Vec::new();
    collect(saved, &mut ids);
    ids
}

fn collect(saved: &Value, ids: &mut Vec<Uuid>) {
    match saved {
        Value::String(text) => ids.extend(Uuid::try_parse(text)),
        Value::Array(values) => values.iter().for_each(|value| collect(value, ids)),
        Value::Object(fields) => fields.values().for_each(|value| collect(value, ids)),
        _ => {}
    }
}
