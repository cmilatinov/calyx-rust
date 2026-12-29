use super::*;
use approx::assert_abs_diff_eq;
use std::f32::consts::{FRAC_PI_2, PI};

const HIP: Vec3 = Vec3::new(0.0, 1.0, 0.0);
const SOLE: Vec3 = Vec3::new(0.0, -0.1, 0.0);
const DT: f32 = 1.0 / 60.0;

fn on_target(root: Vec3, lengths: [f32; 2], target: Vec3, bend: Vec3) -> Limb {
    let limb = Limb::solve(&root, lengths, &target, &bend);
    let [upper, lower] = limb.lengths();
    assert_abs_diff_eq!(upper, lengths[0], epsilon = 1e-5);
    assert_abs_diff_eq!(lower, lengths[1], epsilon = 1e-5);
    limb
}

#[test]
fn a_limb_reaches_its_target_and_bends_as_asked() {
    for lengths in [[0.5, 0.5], [0.3, 0.6], [0.6, 0.3]] {
        for bend in [Vec3::x(), -Vec3::x(), Vec3::z(), vec3(1.0, -3.0, 0.5)] {
            let target = vec3(0.1, 0.35, 0.1);
            let limb = on_target(HIP, lengths, target, bend);
            assert_abs_diff_eq!(limb.end, target, epsilon = 1e-5);
            let way = (target - HIP).normalize();
            let side = limb.middle - HIP - way * (limb.middle - HIP).dot(&way);
            let asked = bend - way * bend.dot(&way);
            assert!(side.normalize().dot(&asked.normalize()) > 0.999);
        }
    }
}

#[test]
fn a_limb_stretches_and_folds_toward_what_it_cannot_reach() {
    let far = on_target(HIP, [0.5, 0.4], vec3(0.0, 1.0, 7.0), Vec3::y());
    assert_abs_diff_eq!(far.end, vec3(0.0, 1.0, 0.9), epsilon = 1e-5);
    let near = on_target(HIP, [0.5, 0.4], vec3(0.0, 1.0, 0.01), Vec3::y());
    assert_abs_diff_eq!(near.end, vec3(0.0, 1.0, 0.1), epsilon = 1e-5);
}

#[test]
fn a_limb_goes_into_a_stretch_without_a_jump() {
    let mut was = Limb::solve(&HIP, [0.5, 0.4], &vec3(0.0, 1.0, 0.8), &Vec3::y());
    for i in 1..2000 {
        let target = vec3(0.0, 1.0, 0.8 + i as f32 * 1e-4);
        let limb = Limb::solve(&HIP, [0.5, 0.4], &target, &Vec3::y());
        assert!((limb.middle - was.middle).norm() < 0.01);
        was = limb;
    }
}

#[test]
fn a_limb_comes_as_near_as_its_bend_lets_it() {
    for degrees in [0.0_f32, 40.0, 90.0, 135.0, 180.0] {
        let near = Limb::nearest([0.5, 0.4], degrees.to_radians());
        let limb = Limb::solve(&HIP, [0.5, 0.4], &(HIP + Vec3::z() * near), &Vec3::y());
        let bend = (limb.middle - limb.root).angle(&(limb.end - limb.middle));
        assert_abs_diff_eq!(bend.to_degrees(), degrees, epsilon = 0.1);
    }
}

#[test]
fn a_limb_without_a_direction_is_still_a_limb() {
    for (lengths, target, bend) in [
        ([0.5, 0.5], HIP, Vec3::z()),
        ([0.5, 0.4], HIP, Vec3::zeros()),
        // The bend points at the target.
        ([0.5, 0.4], vec3(0.0, 0.4, 0.0), Vec3::y()),
        ([0.5, 0.4], vec3(0.0, 0.4, 0.0), Vec3::zeros()),
    ] {
        let limb = on_target(HIP, lengths, target, bend);
        assert!([limb.middle, limb.end]
            .iter()
            .flatten()
            .all(|x| x.is_finite()));
    }
}

#[test]
fn turns_take_the_bones_to_the_solved_limb() {
    let was = Limb {
        root: HIP,
        middle: vec3(0.0, 0.5, 0.1),
        end: vec3(0.0, 0.1, 0.0),
    };
    for target in [
        vec3(0.3, 0.3, 0.2),
        vec3(0.0, 1.8, 0.0),
        vec3(0.0, 0.5, -0.5),
    ] {
        let to = Limb::solve(&HIP, was.lengths(), &target, &Vec3::z());
        let [upper, lower] = was.turns(&to);
        let middle = HIP + upper * (was.middle - HIP);
        assert_abs_diff_eq!(middle, to.middle, epsilon = 1e-4);
        let end = middle + lower * (was.end - was.middle);
        assert_abs_diff_eq!(end, to.end, epsilon = 1e-4);
    }
}

#[test]
fn a_look_turns_to_its_target_and_stops_at_its_limit() {
    let (from, to) = (Vec3::z(), Vec3::x());
    assert_abs_diff_eq!(turn_toward(&from, &to, PI) * from, to, epsilon = 1e-5);
    let half = turn_toward(&from, &to, 0.5);
    assert_abs_diff_eq!(half.angle(), 0.5, epsilon = 1e-5);
    assert!((half * from).x > 0.0);
    let behind = turn_toward(&from, &-from, FRAC_PI_2);
    assert_abs_diff_eq!(behind.angle(), FRAC_PI_2, epsilon = 1e-5);
    assert_eq!(turn_toward(&from, &from, 1.0), UnitQuaternion::identity());
    assert_eq!(
        turn_toward(&from, &Vec3::zeros(), 1.0),
        UnitQuaternion::identity()
    );
}

#[test]
fn hips_go_down_as_far_as_a_leg_needs() {
    let ankle = vec3(0.3, -0.2, 0.0);
    let down = drop_to_reach(&HIP, &ankle, 1.0, &Vec3::y());
    assert_abs_diff_eq!((HIP - Vec3::y() * down - ankle).norm(), 1.0, epsilon = 1e-5);
    assert_eq!(
        drop_to_reach(&HIP, &vec3(0.0, 0.2, 0.0), 1.0, &Vec3::y()),
        0.0
    );
    // No height brings a foot this far to the side into reach.
    assert_eq!(
        drop_to_reach(&HIP, &vec3(2.0, 0.0, 0.0), 1.0, &Vec3::y()),
        0.0
    );
}

/// A foot of someone who walks along z at 1 m/s and stands on it for half of each second.
fn walk(time: f32) -> FootStep {
    let part = time.rem_euclid(1.0);
    let (z, height) = if part < 0.5 {
        (0.25 - part, 0.0)
    } else {
        let part = (part - 0.5) * 2.0;
        (-0.25 + part * 0.5, 0.15 * (part * PI).sin())
    };
    FootStep {
        pose: FootPose {
            ankle: vec3(0.0, 0.1 + height, time + z),
            rotation: UnitQuaternion::identity(),
        },
        sole: SOLE,
        up: Vec3::y(),
        height,
        velocity: Vec3::zeros(),
        down: part < 0.5,
        hip: vec3(0.0, 1.0, time),
        leg: 1.2,
    }
}

fn slope(p: &Vec3) -> Option<Ground> {
    Some(Ground {
        rise: 0.2 * p.z - p.y,
        normal: vec3(0.0, 1.0, -0.2).normalize(),
    })
}

#[test]
fn a_foot_stands_on_a_slope_and_stays_there() {
    let mut foot = FootPlacement::default();
    let mut was: Option<FootPose> = None;
    let mut stood = 0;
    for i in 0..300 {
        let step = walk(i as f32 * DT);
        let pose = foot.step(&step, DT, slope);
        if step.down {
            stood += 1;
            assert_eq!(foot.held(), Some(&pose), "frame {i}");
            let sole = pose.ankle + pose.rotation * SOLE;
            assert_abs_diff_eq!(sole.y, 0.2 * sole.z, epsilon = 1e-4);
            let normal = slope(&sole).unwrap().normal;
            assert_abs_diff_eq!(pose.rotation * Vec3::y(), normal, epsilon = 1e-4);
        }
        if let Some(was) = was.replace(pose) {
            assert!(
                (pose.ankle - was.ankle).norm() < 0.09,
                "a jump in frame {i}"
            );
        }
    }
    assert!(stood > 140);
}

#[test]
fn a_foot_out_of_reach_lets_go_and_waits_for_its_next_step() {
    let mut foot = FootPlacement::default();
    let step = |z: f32, down: bool| FootStep {
        hip: vec3(0.0, 1.0, z),
        leg: 1.0,
        down,
        ..walk(0.25 + 0.0 * z)
    };
    foot.step(&step(0.25, true), DT, slope);
    assert!(foot.held().is_some());
    for _ in 0..20 {
        foot.step(&step(2.0, true), DT, slope);
        assert!(foot.held().is_none());
    }
    // Back in reach but still the same step.
    foot.step(&step(0.25, true), DT, slope);
    assert!(foot.held().is_none());
    foot.step(&step(0.25, false), DT, slope);
    foot.step(&step(0.25, true), DT, slope);
    assert!(foot.held().is_some());
}

#[test]
fn a_foot_without_ground_keeps_its_animation() {
    let mut foot = FootPlacement::default();
    for i in 0..90 {
        let step = walk(i as f32 * DT);
        let pose = foot.step(&step, DT, |_| None);
        assert_abs_diff_eq!(pose.ankle, step.pose.ankle, epsilon = 1e-5);
        assert_eq!(foot.held(), None);
    }
}

#[test]
fn a_foot_stands_on_a_wall() {
    let mut foot = FootPlacement::default();
    // The wall is the plane x = 0.3, which the animation takes for x = 0.
    let up = -Vec3::x();
    let turned = UnitQuaternion::rotation_between(&Vec3::y(), &up).unwrap();
    let step = FootStep {
        pose: FootPose {
            ankle: vec3(-0.1, 1.0, 0.0),
            rotation: turned,
        },
        up,
        height: 0.0,
        hip: vec3(-0.5, 1.2, 0.0),
        ..walk(0.0)
    };
    let pose = foot.step(&step, DT, |p| {
        Some(Ground {
            rise: p.x - 0.3,
            normal: -Vec3::x(),
        })
    });
    assert_abs_diff_eq!((pose.ankle + pose.rotation * SOLE).x, 0.3, epsilon = 1e-5);
}

#[test]
fn a_foot_that_lets_go_comes_back_without_a_jump() {
    let mut foot = FootPlacement::default();
    let at = |z: f32, yaw: f32| FootStep {
        pose: FootPose {
            ankle: vec3(0.0, 0.1, z),
            rotation: UnitQuaternion::from_axis_angle(&Vec3::y_axis(), yaw),
        },
        leg: 0.95,
        hip: vec3(0.0, 1.0, z),
        ..walk(0.0)
    };
    let mut was = foot.step(&at(0.0, 0.0), DT, slope);
    let (mut far, mut turn) = (0.0f32, 0.0f32);
    // Its body goes on and turns while the foot is still down, until the leg is too short.
    for i in 1..120 {
        let t = (i as f32 * 0.02).min(1.0);
        let pose = foot.step(&at(0.5 * t, 0.7 * t), DT, slope);
        far = far.max((pose.ankle - was.ankle).norm());
        turn = turn.max(pose.rotation.angle_to(&was.rotation));
        was = pose;
    }
    assert!(foot.held().is_none());
    assert!(
        far < 0.12 && turn < 0.25,
        "it jumped {far} m and {turn} radians"
    );
    let end = at(0.5, 0.7).pose;
    assert_abs_diff_eq!(was.ankle.z, end.ankle.z, epsilon = 0.03);
}

#[test]
fn a_foot_lands_on_the_ground_where_it_is_and_not_where_its_animation_is() {
    let mut foot = FootPlacement::default();
    let stair = |p: &Vec3| {
        Some(Ground {
            rise: if p.z > 0.2 { 0.2 } else { 0.0 } - p.y,
            normal: Vec3::y(),
        })
    };
    let at = |z: f32, down: bool| {
        let height = if down { 0.0 } else { 0.05 };
        FootStep {
            pose: FootPose {
                ankle: vec3(0.0, 0.1 + height, z),
                rotation: UnitQuaternion::identity(),
            },
            down,
            height,
            hip: vec3(0.0, 0.8, 0.1),
            ..walk(0.0)
        }
    };
    foot.step(&at(0.0, true), DT, stair);
    foot.step(&at(0.4, false), DT, stair);
    let pose = foot.step(&at(0.4, true), DT, stair);
    let sole = pose.ankle + pose.rotation * SOLE;
    assert!(sole.z < 0.2, "it is still on its way");
    assert_abs_diff_eq!(sole.y, 0.0, epsilon = 1e-5);
}

#[test]
fn a_foot_that_lands_again_at_once_does_not_turn() {
    let mut foot = FootPlacement::default();
    let at = |yaw: f32, down: bool| FootStep {
        pose: FootPose {
            ankle: vec3(0.0, 0.1, 0.0),
            rotation: UnitQuaternion::from_axis_angle(&Vec3::y_axis(), yaw),
        },
        down,
        ..walk(0.0)
    };
    let first = foot.step(&at(0.0, true), DT, slope);
    let lifted = foot.step(&at(0.7, false), DT, slope);
    assert_eq!(lifted, first);
    let landed = foot.step(&at(0.7, true), DT, slope);
    assert!(foot.held().is_some());
    assert!(landed.rotation.angle_to(&first.rotation) < 0.05);
    assert!((landed.ankle - first.ankle).norm() < 0.01);
    let normal = slope(&landed.ankle).unwrap().normal;
    assert_abs_diff_eq!(landed.rotation * Vec3::y(), normal, epsilon = 1e-4);
}

#[test]
fn a_foot_in_the_air_is_above_an_edge_before_it_gets_there() {
    // A step 0.15 high begins at z = 0.6, and the foot swings toward it 2 cm above the ground.
    let step_up = |p: &Vec3| {
        Some(Ground {
            rise: if p.z > 0.6 { 0.15 } else { 0.0 },
            normal: Vec3::y(),
        })
    };
    let mut foot = FootPlacement::default();
    let mut last: Option<Vec3> = None;
    for frame in 0..60 {
        let z = 3.0 * frame as f32 * DT;
        let mut step = walk(0.0);
        step.pose.ankle = vec3(0.0, 0.1 + 0.02, z);
        step.height = 0.02;
        step.velocity = vec3(0.0, 0.0, 3.0);
        step.down = false;
        step.hip = vec3(0.0, 1.0, z);
        let ankle = foot.step(&step, DT, step_up).ankle;
        if (0.5..0.6).contains(&z) {
            assert!(ankle.y > 0.1 + 0.15, "{ankle:?}");
        }
        if z < 0.2 {
            assert!((ankle.y - 0.12).abs() < 1e-3, "{ankle:?}");
        }
        if let Some(last) = last.replace(ankle) {
            assert!((ankle.y - last.y).abs() < 0.06, "{last:?} to {ankle:?}");
        }
    }
}

#[test]
fn a_sole_is_on_the_higher_side_of_an_edge_and_in_a_bend_touches_both() {
    let up = Vec3::y();
    let ball = vec3(0.0, 0.0, 0.15);
    let flat = |rise: f32| Ground { rise, normal: up };
    let below = |heel, toes| Ground::below_sole(heel, toes, &ball, &up).unwrap();
    for (heel, toes, rise) in [(0.0, 0.1, 0.1), (0.1, 0.0, 0.1), (0.2, 0.2, 0.2)] {
        let ground = below(Some(flat(heel)), Some(flat(toes)));
        assert!((ground.rise - rise).abs() < 1e-6 && ground.normal == up);
    }
    assert_eq!(below(None, Some(flat(0.1))).rise, 0.1);
    assert_eq!(below(Some(flat(0.1)), None).rise, 0.1);

    // A slope of 0.5 along z.
    let normal = vec3(0.0, 1.0, -0.5).normalize();
    let on_slope = |rise: f32| Ground { rise, normal };
    let same = below(Some(on_slope(0.1)), Some(on_slope(0.1 + 0.075)));
    assert!((same.rise - 0.1).abs() < 1e-5 && (same.normal - normal).norm() < 1e-5);
    // The foot of the slope is halfway between the two: the sole goes from one to the other.
    let bend = below(Some(flat(0.0)), Some(on_slope(0.0375)));
    let at_ball = -bend.normal.z / bend.normal.y * ball.z;
    assert!(bend.rise == 0.0 && (at_ball - 0.0375).abs() < 1e-5);
    // Past its top it lies on the flat ground.
    let top = below(Some(on_slope(0.0)), Some(flat(0.0375)));
    assert!((top.rise - 0.0375).abs() < 1e-6 && top.normal == up);
}
