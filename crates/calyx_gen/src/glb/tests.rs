use serde_json::{json, Value};

use super::Glb;

/// A GLB with a mesh of 5 bytes, the image `lamp_color` and 4 more bytes.
fn lamp() -> Glb {
    let json = json!({
        "buffers": [{ "byteLength": 16 }],
        "bufferViews": [
            { "byteLength": 5 },
            { "byteOffset": 8, "byteLength": 3 },
            { "byteOffset": 12, "byteLength": 4 },
        ],
        "images": [{ "name": "lamp_color", "bufferView": 1 }],
        "meshes": [{ "name": "lamp" }],
    });
    let bin = b"mesh!\0\0\0old\0last".to_vec();
    Glb { json, bin }
}

#[test]
fn a_new_image_leaves_the_rest_of_the_file_alone() {
    let mut glb = lamp();
    glb.set_image("lamp_color", b"longer than before").unwrap();
    let file = glb.write();
    assert_eq!(file.len() % 4, 0);
    let length = u32::from_le_bytes(file[8..12].try_into().unwrap());
    assert_eq!(length as usize, file.len());

    let read = Glb::read(&file).unwrap();
    assert_eq!(read.image("lamp_color").unwrap(), b"longer than before");
    let views: &Vec<Value> = read.json["bufferViews"].as_array().unwrap();
    assert_eq!(read.data_of(&views[0]).unwrap(), b"mesh!");
    assert_eq!(read.data_of(&views[2]).unwrap(), b"last");
    assert!(views
        .iter()
        .all(|view| view["byteOffset"].as_u64().unwrap() % 4 == 0));
    assert_eq!(read.json["meshes"], json!([{ "name": "lamp" }]));
}

#[test]
fn a_file_without_the_image_is_refused() {
    assert!(lamp().set_image("lamp_normal", b"new").is_err());
    assert!(Glb::read(b"glTF").is_err());
    let cut = lamp().write();
    assert!(Glb::read(&cut[..cut.len() - 8]).is_err());
}

#[test]
fn what_lies_on_its_back_is_stood_up() {
    let mut glb = Glb::of(json!({ "nodes": [{ "mesh": 0 }] }));
    glb.stand_up().unwrap();
    let turn: Vec<f64> = serde_json::from_value(glb.json["nodes"][0]["rotation"].clone()).unwrap();
    // The head of what lies on its back is at -Z, and its face looks up.
    let [x, _, _, w] = turn[..] else {
        panic!("{turn:?}")
    };
    let turned = |[_, y, z]: [f64; 3]| {
        let (sine, cosine) = (2.0 * x * w, w * w - x * x);
        [y * cosine - z * sine, y * sine + z * cosine].map(f64::round)
    };
    assert_eq!(turned([0.0, 0.0, -1.0]), [1.0, 0.0], "the head is up");
    assert_eq!(
        turned([0.0, 1.0, 0.0]),
        [0.0, 1.0],
        "the face looks along +Z"
    );
    assert!(glb.stand_up().is_err(), "it stands already");
}
