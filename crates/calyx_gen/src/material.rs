//! Writing `.cxmat` materials.

use serde_json::{json, Value};
use uuid::Uuid;

/// `engine/shaders/mesh/pbr`.
const SHADER: &str = "869cbd32-a789-f19d-3e24-5207f558d1c2";

/// The text of a material with the textures of these ids. `orm` has the
/// occlusion in R, the roughness in G and the metalness in B.
pub fn pbr_material(color: Uuid, normal: Uuid, orm: Uuid) -> String {
    let texture = |id: Uuid| json!({ "Texture2D": { "Asset": id.to_string() } });
    material(vec![
        variable(0, "base_color_texture", None, texture(color)),
        variable(3, "metallic_roughness_texture", None, texture(orm)),
        variable(5, "normal_texture", None, texture(normal)),
        variable(9, "occlusion_texture", None, texture(orm)),
        // These multiply the textures.
        variable(2, "metallic", Some((0, 4)), json!({ "Float": 1.0 })),
        variable(2, "roughness", Some((4, 4)), json!({ "Float": 1.0 })),
    ])
}

/// The text of a rough material of one linear color.
pub fn plain_material(color: [f32; 4]) -> String {
    material(vec![
        variable(2, "roughness", Some((4, 4)), json!({ "Float": 0.9 })),
        variable(
            2,
            "base_color_factor",
            Some((32, 16)),
            json!({ "Color": color }),
        ),
    ])
}

/// The engine adds the variables that are left out, with their defaults.
fn material(variables: Vec<Value>) -> String {
    let material = json!({ "shader": SHADER, "variables": variables });
    serde_json::to_string_pretty(&material).expect("JSON values serialize")
}

fn variable(binding: u32, name: &str, place: Option<(u32, u32)>, value: Value) -> Value {
    json!({
        "group": 3,
        "binding": binding,
        "name": name,
        "offset": place.map(|(offset, _)| offset),
        "span": place.map(|(_, span)| span),
        "value": value,
    })
}
