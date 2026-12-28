use std::collections::BTreeMap;

use serde_json::json;

use super::{read, Bones};
use crate::glb::Glb;

/// A character whose bones are called so, each with the number of the one that holds it.
fn character(bones: &[(&str, usize)]) -> Glb {
    let mut nodes: Vec<_> = bones
        .iter()
        .map(|(name, _)| json!({ "name": name }))
        .collect();
    for (number, (_, parent)) in bones.iter().enumerate().skip(1) {
        let node = nodes[*parent].as_object_mut().unwrap();
        let children = node.entry("children").or_insert(json!([]));
        children.as_array_mut().unwrap().push(json!(number));
    }
    let joints: Vec<_> = (0..bones.len()).collect();
    Glb::of(json!({ "nodes": nodes, "skins": [{ "joints": joints }] }))
}

const UNREAL: [(&str, usize); 19] = [
    ("root", 0),
    ("pelvis", 0),
    ("spine_01", 1),
    ("spine_02", 2),
    ("neck_01", 3),
    ("head", 4),
    ("clavicle_l", 3),
    ("upperarm_l", 6),
    ("lowerarm_l", 7),
    ("lowerarm_twist_l", 8),
    ("hand_l", 9),
    ("upperarm_r", 3),
    ("lowerarm_r", 11),
    ("hand_r", 12),
    ("thigh_l", 1),
    ("calf_l", 14),
    ("foot_l", 15),
    ("thigh_r", 1),
    ("calf_r", 17),
];

#[test]
fn names_of_common_skeletons_are_understood() {
    for (name, side, part) in [
        ("mixamorig:LeftUpLeg", Some("left"), "upleg"),
        ("mixamorigRightForeArm", Some("right"), "forearm"),
        ("Bip01 L UpperArm", Some("left"), "upperarm"),
        ("upper_arm.R", Some("right"), "upperarm"),
        ("DEF-thigh.L.001", Some("left"), "thigh"),
        ("hand_r", Some("right"), "hand"),
        ("LeftHandIndex1", Some("left"), "handindex"),
        ("spine_03", None, "spine"),
    ] {
        assert_eq!(read(name), (side, part.to_string()), "{name}");
    }
}

#[test]
fn every_bone_gets_its_part() {
    let mut bones = UNREAL.to_vec();
    bones.push(("foot_r", 18));
    let found = Bones::find(&character(&bones), &BTreeMap::new()).unwrap();
    assert_eq!(found.hips, "pelvis");
    assert_eq!(found.spine, ["spine_01", "spine_02"]);
    assert_eq!(found.neck, ["neck_01"]);
    assert_eq!(found.limbs["left_shoulder"], "clavicle_l");
    assert_eq!(found.limbs["left_forearm"], "lowerarm_l");
    assert_eq!(found.limbs["right_shin"], "calf_r");
    assert!(!found.limbs.contains_key("right_shoulder"));
}

#[test]
fn a_missing_bone_can_be_named() {
    let mut bones = UNREAL.to_vec();
    bones.push(("hoof", 18));
    let glb = character(&bones);
    let failed = Bones::find(&glb, &BTreeMap::new()).unwrap_err();
    assert!(failed.contains("no bone for right_foot"), "{failed}");
    assert!(failed.contains("hoof"), "{failed}");
    let named = |part: &str, name: &str| BTreeMap::from([(part.to_string(), name.to_string())]);
    let found = Bones::find(&glb, &named("right_foot", "hoof")).unwrap();
    assert_eq!(found.limbs["right_foot"], "hoof");
    let failed = Bones::find(&glb, &named("right_hoof", "hoof")).unwrap_err();
    assert!(failed.contains("no part called right_hoof"), "{failed}");
}
