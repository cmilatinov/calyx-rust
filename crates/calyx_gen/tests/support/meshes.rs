//! Reads the meshes of a GLB.

use std::collections::BTreeMap;

use serde_json::Value;

/// The JSON and the binary part of a GLB.
pub fn contents(glb: &[u8]) -> (Value, &[u8]) {
    let length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let gltf = serde_json::from_slice(&glb[20..20 + length]).unwrap();
    (gltf, &glb[20 + length + 8..])
}

/// A point of a mesh: where it is, where its face looks, and its place in the
/// texture.
#[derive(Clone, Copy)]
pub struct Corner {
    pub at: [f64; 3],
    pub normal: [f64; 3],
    pub texture: [f64; 2],
}

/// The triangles of each mesh in a GLB whose nodes have no transform.
pub fn triangles(gltf: &Value, bin: &[u8]) -> BTreeMap<String, Vec<[Corner; 3]>> {
    let number = |value: &Value| value.as_u64().unwrap_or(0) as usize;
    let read = |accessor: &Value, width: usize, size: usize| -> Vec<Vec<u8>> {
        let accessor = &gltf["accessors"][number(accessor)];
        let view = &gltf["bufferViews"][number(&accessor["bufferView"])];
        let start = number(&view["byteOffset"]) + number(&accessor["byteOffset"]);
        bin[start..start + number(&accessor["count"]) * width * size]
            .chunks(width * size)
            .map(<[u8]>::to_vec)
            .collect()
    };
    let floats = |accessor: &Value, width: usize| -> Vec<Vec<f64>> {
        let float = |bytes: &[u8]| f64::from(f32::from_le_bytes(bytes.try_into().unwrap()));
        read(accessor, width, 4)
            .iter()
            .map(|element| element.chunks(4).map(float).collect())
            .collect()
    };
    let mut meshes = BTreeMap::new();
    for node in gltf["nodes"].as_array().unwrap() {
        assert!(node["translation"].is_null() && node["rotation"].is_null());
        let primitive = &gltf["meshes"][number(&node["mesh"])]["primitives"][0];
        let attribute = |name: &str, width| floats(&primitive["attributes"][name], width);
        let (at, normal) = (attribute("POSITION", 3), attribute("NORMAL", 3));
        let texture = attribute("TEXCOORD_0", 2);
        assert_eq!(
            gltf["accessors"][number(&primitive["indices"])]["componentType"],
            5123
        );
        let corners: Vec<Corner> = read(&primitive["indices"], 1, 2)
            .iter()
            .map(|index| {
                let index = usize::from(u16::from_le_bytes([index[0], index[1]]));
                Corner {
                    at: at[index][..].try_into().unwrap(),
                    normal: normal[index][..].try_into().unwrap(),
                    texture: texture[index][..].try_into().unwrap(),
                }
            })
            .collect();
        let name = node["name"].as_str().unwrap().to_string();
        meshes.insert(
            name,
            corners.chunks(3).map(|t| t.try_into().unwrap()).collect(),
        );
    }
    meshes
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        a[j] * b[k] - a[k] * b[j]
    })
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

/// Checks that the faces of `triangles` look out, and that Calyx shows their
/// textures unmirrored. It reads the points unchanged, and its space is
/// left-handed: with X to the right and Y up, Z points away from the viewer.
pub fn assert_unmirrored(name: &str, triangles: &[[Corner; 3]]) {
    let (mut area, mut mirrored) = (0.0, 0.0);
    for corners in triangles {
        let [a, b, c] = corners.map(|corner| corner.at);
        let [p, q, r] = corners.map(|corner| corner.texture);
        let sides = [b, c].map(|end| [0, 1, 2].map(|i| end[i] - a[i]));
        // A GLB's faces are counterclockwise in a right-handed space.
        let out = cross(sides[0], sides[1]);
        let normal = [0, 1, 2].map(|i| corners.iter().map(|corner| corner.normal[i]).sum());
        assert!(
            dot(out, normal) > -1e-9,
            "a face of {name} looks in at {a:?}"
        );
        // So they are clockwise in Calyx. The V of a GLB grows down the image,
        // and an unmirrored triangle is clockwise there too.
        let turn = (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
        let size = dot(out, out).sqrt();
        area += size;
        if turn < 0.0 {
            mirrored += size;
        }
    }
    // The unwrapping may fold a sliver.
    let share = mirrored / area;
    assert!(share < 0.01, "{share:.3} of {name} is mirrored");
}
