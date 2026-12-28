use super::*;

/// The bone names in `recorded.py`, in its order.
fn recorded() -> Vec<String> {
    let script = include_str!("../recorded.py");
    let table = script.split("RECORDED = [").nth(1).unwrap();
    let table = table.split("\n]").next().unwrap();
    let line = |line: &str| {
        line.trim()
            .strip_prefix("(\"")?
            .split('"')
            .next()
            .map(String::from)
    };
    table.lines().filter_map(line).collect()
}

#[test]
fn the_bones_are_those_that_the_scripts_read() {
    assert_eq!(recorded(), BONES);
}

#[test]
fn bones_are_found_by_name_and_hand_ends_stay_straight() {
    // Another order than that of the motion, with a finger that it does not have.
    let mut joints: Vec<String> = BONES.iter().rev().map(|bone| bone.to_string()).collect();
    joints.insert(3, "LeftHandThumb1".to_string());
    let mut turns = vec![0.0; 2 * joints.len() * 3];
    let mut turn = |frame: usize, joint: &str, by: [f32; 3]| {
        let at = joints.iter().position(|name| name == joint).unwrap();
        let start = (frame * joints.len() + at) * 3;
        turns[start..start + 3].copy_from_slice(&by);
    };
    let quarter = std::f32::consts::FRAC_PI_2;
    turn(0, "Hips", [0.0, quarter, 0.0]);
    turn(1, "LeftShin", [2.0 * quarter, 0.0, 0.0]);
    turn(1, "LeftHandThumb1", [1.0, 0.0, 0.0]);
    turn(1, "RightHandMiddleEnd", [0.0, 0.0, 1.0]);

    let found = turns_of_bones(&joints, &turns).unwrap();
    assert_eq!(found.len(), 2 * 30 * 4);
    let half = std::f32::consts::FRAC_1_SQRT_2;
    for (number, is) in found.as_chunks::<4>().0.iter().enumerate() {
        let wanted = match (number / 30, BONES[number % 30]) {
            (0, "Hips") => [0.0, half, 0.0, half],
            (1, "LeftShin") => [1.0, 0.0, 0.0, 0.0],
            _ => [0.0, 0.0, 0.0, 1.0],
        };
        let near = is.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 1e-6);
        assert!(near, "{}: {is:?}", BONES[number % 30]);
    }
}

#[test]
fn a_motion_without_a_bone_is_refused() {
    let joints: Vec<String> = BONES[..29].iter().map(|bone| bone.to_string()).collect();
    let failed = turns_of_bones(&joints, &vec![0.0; 29 * 3]).unwrap_err();
    assert!(failed.contains("has no RightToeBase"), "{failed}");
}

#[test]
fn what_the_script_leaves_becomes_a_motion() {
    let folder = std::env::temp_dir().join(format!("calyx_gen_video_{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let bytes =
        |numbers: &[f32]| -> Vec<u8> { numbers.iter().flat_map(|n| n.to_le_bytes()).collect() };
    std::fs::write(
        folder.join("soma_joints.json"),
        serde_json::to_string(&BONES).unwrap(),
    )
    .unwrap();
    std::fs::write(folder.join("soma_turns.f32"), bytes(&[0.0; 90])).unwrap();
    std::fs::write(folder.join("soma_hips.f32"), bytes(&[0.1, 0.9, 0.2])).unwrap();
    convert(&folder).unwrap();
    let hips = std::fs::read(folder.join(MOTION[0])).unwrap();
    let turns = std::fs::read(folder.join(MOTION[1])).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(hips, bytes(&[0.1, 0.9, 0.2]));
    assert_eq!(turns.len(), 30 * 4 * 4);
}
