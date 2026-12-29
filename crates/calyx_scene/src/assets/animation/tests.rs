use super::{Animation, AnimationKeyFrames, QuatKeyFrame, VectorKeyFrame};
use crate::assets::error::AssetError;
use crate::assets::Asset;
use crate::math::Transform;
use crate::test_support::test_game_context;
use nalgebra::Unit;
use nalgebra_glm::{Quat, Vec3};
use std::collections::HashMap;
use std::fs;
use uuid::Uuid;

#[test]
fn from_file_returns_error_for_missing_file() {
    let context = test_game_context().registries;
    let path = std::env::temp_dir().join(format!("missing-{}.cxanimclip", Uuid::new_v4()));
    let result = Animation::from_file(&context, &path);
    let Err(err) = result else {
        panic!("missing file should fail");
    };

    assert_eq!(err.kind, AssetError::LoadError.kind);
    assert_eq!(err.asset_type, Some(Animation::asset_name()));
    assert_eq!(err.path.as_deref(), Some(path.as_path()));
}

#[test]
fn animation_round_trips_standalone_json_file() {
    let context = test_game_context().registries;
    let path = std::env::temp_dir().join(format!("animation-{}.cxanimclip", Uuid::new_v4()));
    let mut node_keyframes = HashMap::new();
    node_keyframes.insert(
        "Turret".to_string(),
        AnimationKeyFrames {
            positions: vec![VectorKeyFrame {
                value: Vec3::new(1.0, 2.0, 3.0),
                time: 0.25,
            }],
            rotations: vec![QuatKeyFrame {
                value: Unit::<Quat>::from_quaternion(Quat::new(1.0, 0.0, 0.0, 0.0)),
                time: 0.5,
            }],
            scaling: vec![VectorKeyFrame {
                value: Vec3::new(2.0, 2.0, 2.0),
                time: 0.75,
            }],
        },
    );
    let animation = Animation {
        node_keyframes,
        duration: 2.0,
        ticks_per_second: 24.0,
    };

    animation.to_file(&path).expect("failed to write animation");
    let loaded = Animation::from_file(&context, &path)
        .expect("failed to read animation")
        .asset;
    let _ = fs::remove_file(&path);

    assert_eq!(loaded.duration, 2.0);
    assert_eq!(loaded.ticks_per_second, 24.0);
    let keyframes = loaded
        .node_keyframes
        .get("Turret")
        .expect("missing node keyframes");
    assert_eq!(keyframes.positions[0].value, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(keyframes.positions[0].time, 0.25);
    assert_eq!(keyframes.rotations[0].value.quaternion().w, 1.0);
    assert_eq!(keyframes.rotations[0].time, 0.5);
    assert_eq!(keyframes.scaling[0].value, Vec3::new(2.0, 2.0, 2.0));
    assert_eq!(keyframes.scaling[0].time, 0.75);
}

fn bind_pose() -> Transform {
    Transform::from_xyz(1.0, 2.0, 3.0)
}

#[test]
fn find_keyframes_on_empty_channel_returns_none() {
    let keyframes: Vec<VectorKeyFrame> = vec![];
    assert!(AnimationKeyFrames::find_keyframes(&keyframes, 0.0, |k| k.time as f32).is_none());
}

#[test]
fn keys_sharing_a_time_switch_value_at_that_time() {
    // A step from 1 to 2 at one tick, as the glTF importer writes it.
    let key = |time: f64, x: f32| VectorKeyFrame {
        value: Vec3::new(x, 0.0, 0.0),
        time,
    };
    let keyframes = AnimationKeyFrames {
        positions: vec![key(0.0, 1.0), key(1.0, 1.0), key(1.0, 2.0), key(2.0, 2.0)],
        rotations: vec![],
        scaling: vec![],
    };
    let x_at = |ticks: f32| keyframes.transform(ticks, &bind_pose()).position.x;

    assert_eq!(x_at(0.5), 1.0);
    assert_eq!(x_at(0.999), 1.0);
    assert_eq!(x_at(1.0), 2.0);
    assert_eq!(x_at(1.5), 2.0);
    assert_eq!(x_at(2.0), 2.0);
}

#[test]
fn linear_keys_interpolate_and_hold_past_the_ends() {
    let key = |time: f64, x: f32| VectorKeyFrame {
        value: Vec3::new(x, 0.0, 0.0),
        time,
    };
    let keyframes = AnimationKeyFrames {
        positions: vec![key(1.0, 0.0), key(2.0, 4.0), key(3.0, 2.0)],
        rotations: vec![],
        scaling: vec![],
    };
    let x_at = |ticks: f32| keyframes.transform(ticks, &bind_pose()).position.x;

    assert_eq!(x_at(0.0), 0.0);
    assert_eq!(x_at(1.5), 2.0);
    assert_eq!(x_at(2.0), 4.0);
    assert_eq!(x_at(2.5), 3.0);
    assert_eq!(x_at(4.0), 2.0);
}

#[test]
fn empty_channels_keep_bind_pose() {
    let keyframes = AnimationKeyFrames {
        positions: vec![],
        rotations: vec![],
        scaling: vec![],
    };
    let result = keyframes.transform(0.5, &bind_pose());
    assert_eq!(result.position, bind_pose().position);
    assert_eq!(result.rotation, bind_pose().rotation);
    assert_eq!(result.scale, bind_pose().scale);
}
