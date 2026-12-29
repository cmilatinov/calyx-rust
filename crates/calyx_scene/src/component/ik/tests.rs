use super::*;
use crate::assets::animation::{Animation, AnimationKeyFrames, VectorKeyFrame};
use crate::assets::animation_graph::{
    AnimationClip, AnimationGraph, AnimationMotion, AnimationNode, AnimationTransition,
};
use crate::assets::AssetRef;
use crate::component::{
    ColliderShape, CollisionGroups, ComponentCollider, ComponentEventContext, ComponentReset,
    ComponentSkinnedMesh, GroupMask, HookTarget,
};
use crate::scene::GameObjectRef;
use crate::test_support::{test_scene, HeadlessSceneRunner};
use nalgebra_glm::vec3;
use std::collections::HashMap;
use uuid::Uuid;

const SOLE: f32 = 0.08;

/// Bones as (name, parent, place in the parent), with the parent first.
type Bones = &'static [(&'static str, &'static str, [f32; 3])];

const PERSON: Bones = &[
    ("hips", "", [0.0, 0.98, 0.0]),
    ("chest", "hips", [0.0, 0.3, 0.0]),
    ("neck", "chest", [0.0, 0.2, 0.0]),
    ("head", "neck", [0.0, 0.1, 0.0]),
    ("upper arm", "chest", [0.2, 0.1, 0.0]),
    ("forearm", "upper arm", [0.28, 0.0, -0.03]),
    ("hand", "forearm", [0.25, 0.0, 0.03]),
    ("other upper arm", "chest", [-0.2, 0.1, 0.0]),
    ("other forearm", "other upper arm", [-0.28, 0.0, -0.03]),
    ("other hand", "other forearm", [-0.25, 0.0, 0.03]),
    ("thigh", "hips", [0.1, 0.0, 0.0]),
    ("shin", "thigh", [0.0, -0.45, 0.04]),
    ("foot", "shin", [0.0, -0.45, -0.04]),
    ("other thigh", "hips", [-0.1, 0.0, 0.0]),
    ("other shin", "other thigh", [0.0, -0.45, 0.04]),
    ("other foot", "other shin", [0.0, -0.45, -0.04]),
];

const FEET: [&str; 2] = ["foot", "other foot"];

/// A dog, whose bones have names of their own.
const DOG: Bones = &[
    ("rump", "", [0.0, 0.58, 0.0]),
    ("fl1", "rump", [0.15, 0.0, 0.4]),
    ("fl2", "fl1", [0.0, -0.25, 0.05]),
    ("fl3", "fl2", [0.0, -0.25, -0.05]),
    ("fr1", "rump", [-0.15, 0.0, 0.4]),
    ("fr2", "fr1", [0.0, -0.25, 0.05]),
    ("fr3", "fr2", [0.0, -0.25, -0.05]),
    ("bl1", "rump", [0.15, 0.0, -0.4]),
    ("bl2", "bl1", [0.0, -0.25, 0.05]),
    ("bl3", "bl2", [0.0, -0.25, -0.05]),
    ("br1", "rump", [-0.15, 0.0, -0.4]),
    ("br2", "br1", [0.0, -0.25, 0.05]),
    ("br3", "br2", [0.0, -0.25, -0.05]),
];

const PAWS: [&str; 4] = ["fl3", "fr3", "bl3", "br3"];

/// Positions of bones over a clip that lasts a second.
type Keys = &'static [(&'static str, &'static [(f64, [f32; 3])])];

/// A component with what `change` sets.
fn with<T: Default>(change: impl FnOnce(&mut T)) -> T {
    let mut component = T::default();
    change(&mut component);
    component
}

struct Figure {
    runner: HeadlessSceneRunner,
    body: GameObject,
    bones: HashMap<&'static str, GameObject>,
}

impl Figure {
    /// An animated skeleton at the origin, which plays `clips` one after the other. Each goes over
    /// into the next in half a second.
    fn new(skeleton: Bones, clips: &[Keys]) -> Self {
        let mut scene = test_scene();
        let registries = scene.registries().clone();
        let mut graph = AnimationGraph::default();
        let mut before = None;
        for (index, keys) in clips.iter().enumerate() {
            let node_keyframes = keys.iter().map(|(name, keys)| {
                let positions = keys.iter().map(|(time, value)| VectorKeyFrame {
                    value: Vec3::from(*value),
                    time: *time,
                });
                let frames = AnimationKeyFrames {
                    positions: positions.collect(),
                    rotations: Vec::new(),
                    scaling: Vec::new(),
                };
                (name.to_string(), frames)
            });
            let clip = Animation {
                node_keyframes: node_keyframes.collect(),
                duration: 1.0,
                ticks_per_second: 1.0,
            };
            let clip = registries
                .assets()
                .create(format!("clip {index}"), clip)
                .unwrap();
            let id = Uuid::new_v4();
            let node = graph.add_node(AnimationNode {
                id,
                name: index.to_string(),
                motion: AnimationMotion::AnimationClip(AnimationClip {
                    animation: AssetRef::from_id(clip.id()),
                    ..Default::default()
                }),
                position: Default::default(),
            });
            graph.start_node.get_or_insert(id);
            if let Some(before) = before.replace(node) {
                let transition = AnimationTransition {
                    id: Uuid::new_v4(),
                    name: String::new(),
                    has_exit_time: true,
                    exit_time: 0.1,
                    duration: 0.5,
                    offset: 0.0,
                    conditions: Vec::new(),
                };
                graph.add_edge(before, node, transition);
            }
        }
        let graph = registries
            .assets()
            .create("graph".to_string(), graph)
            .unwrap();

        let body = scene.create(None, None);
        let armature = scene.create(None, Some(body));
        let mut bones = HashMap::new();
        for (name, parent, place) in skeleton {
            let parent = bones.get(parent).copied().unwrap_or(armature);
            let bone = scene.create(None, Some(parent));
            scene.set_transform(bone, &nalgebra_glm::translation(&Vec3::from(*place)));
            let component = ComponentBone {
                name: name.to_string(),
                bind_pose: None,
            };
            scene.add_component(bone, component);
            bones.insert(*name, bone);
        }
        let mesh = scene.create(None, Some(body));
        let root_bone = GameObjectRef::new(scene.uuid(armature));
        scene.add_component(
            mesh,
            ComponentSkinnedMesh {
                root_bone,
                ..Default::default()
            },
        );
        scene.add_component(
            body,
            with(|it: &mut ComponentAnimator| it.animation_graph = AssetRef::from_id(graph.id())),
        );
        Self {
            runner: HeadlessSceneRunner::from_scene(scene),
            body,
            bones,
        }
    }

    fn person() -> Self {
        Self::new(PERSON, &[&[]])
    }

    fn scene(&mut self) -> &mut Scene {
        self.runner.scene_mut()
    }

    /// An object at `place` to aim for.
    fn mark(&mut self, place: Vec3) -> (GameObject, GameObjectRef) {
        let scene = self.scene();
        let object = scene.create(None, None);
        scene.set_transform(object, &nalgebra_glm::translation(&place));
        (object, GameObjectRef::new(scene.uuid(object)))
    }

    fn give<T: Component + 'static>(&mut self, bone: &str, component: T) {
        let bone = self.bones[bone];
        self.scene().add_component(bone, component);
    }

    fn at(&self, bone: &str) -> Vec3 {
        self.runner
            .scene()
            .world_transform(self.bones[bone])
            .position
    }

    /// Where the middle of the sole of a foot is, and which way it faces up.
    fn sole(&self, foot: &str) -> (Vec3, Vec3) {
        let foot = self.runner.scene().world_transform(self.bones[foot]);
        let up = foot.rotation * Vec3::y();
        (foot.position - up * SOLE, up)
    }

    fn move_to(&mut self, place: Vec3) {
        let body = self.body;
        self.scene()
            .set_transform(body, &nalgebra_glm::translation(&place));
    }

    /// Adds a box whose top is at `top`, and which leans by `lean` about the z axis.
    fn floor(&mut self, top: Vec3, half: Vec3, lean: f32) -> GameObject {
        let scene = self.scene();
        let object = scene.create(None, None);
        let place = nalgebra_glm::translation(&top)
            * nalgebra_glm::rotation(lean, &Vec3::z())
            * nalgebra_glm::translation(&vec3(0.0, -half.y, 0.0));
        scene.set_transform(object, &place);
        let shape = ColliderShape::Cuboid { half_extents: half };
        let collider = ComponentCollider {
            shape,
            ..Default::default()
        };
        scene.add_component(object, collider);
        object
    }

    /// Stands on `feet`, with what `change` sets.
    fn stand(&mut self, feet: &[&str], hips: &str, change: impl FnOnce(&mut ComponentFootIk)) {
        let scene = self.runner.scene();
        let mut ik = ComponentFootIk::default();
        ik.feet = feet
            .iter()
            .map(|foot| GameObjectRef::new(scene.uuid(self.bones[foot])))
            .collect();
        ik.hips = GameObjectRef::new(scene.uuid(self.bones[hips]));
        ik.sole_height = SOLE;

        change(&mut ik);
        let body = self.body;
        self.scene().add_component(body, ik);
    }

    fn step(&mut self, frames: usize) {
        self.runner.step_many(frames);
    }

    /// Where all bones are.
    fn pose(&self) -> HashMap<&'static str, Vec3> {
        self.bones
            .keys()
            .map(|name| (*name, self.at(name)))
            .collect()
    }
}

#[track_caller]
fn assert_near(a: Vec3, b: Vec3, within: f32) {
    assert!((a - b).norm() <= within, "{a:?} is not at {b:?}");
}

/// The angle from where the head looks to `target`, in degrees.
fn off_target(figure: &Figure, target: Vec3) -> f32 {
    let head = figure.runner.scene().world_transform(figure.bones["head"]);
    let to = target - head.position;
    (head.rotation * Vec3::z()).angle(&to).to_degrees()
}

/// How far the head looks to the side of straight ahead, in degrees.
fn turned(figure: &Figure, bone: &str) -> f32 {
    let bone = figure.runner.scene().world_transform(figure.bones[bone]);
    bone.rotation.angle().to_degrees()
}

#[test]
fn a_hand_goes_to_its_target_by_its_weight() {
    let mut figure = Figure::person();
    let goal = vec3(0.35, 1.2, 0.3);
    let (_, target) = figure.mark(goal);
    figure.step(1);
    let animated = figure.at("hand");
    figure.give(
        "hand",
        ComponentLimbIk {
            target,
            ..Default::default()
        },
    );
    figure.step(1);
    assert_near(figure.at("hand"), goal, 1e-3);

    let hand = figure.bones["hand"];
    let weigh = |figure: &mut Figure, weight| {
        figure
            .scene()
            .write_component::<ComponentLimbIk, _>(hand, |ik| ik.weight = weight);
        figure.step(1);
        figure.at("hand")
    };
    assert_near(weigh(&mut figure, 0.5), (animated + goal) / 2.0, 1e-3);
    assert_near(weigh(&mut figure, 0.0), animated, 1e-4);
    assert_near(weigh(&mut figure, 1.0), goal, 1e-3);
    figure
        .scene()
        .set_component_enabled::<ComponentLimbIk>(hand, false);
    figure.step(1);
    assert_near(figure.at("hand"), animated, 1e-4);
}

#[test]
fn an_elbow_points_to_its_object_and_a_hand_takes_the_rotation_of_its_target() {
    let mut figure = Figure::person();
    let (object, target) = figure.mark(vec3(0.5, 1.38, 0.1));
    let rotation = nalgebra_glm::rotation(0.7, &Vec3::x());
    let place = figure.scene().transform(object).matrix() * rotation;
    figure.scene().set_transform(object, &place);
    for height in [5.0, -5.0] {
        let (_, bend_toward) = figure.mark(vec3(0.3, height, 0.0));
        figure.give(
            "hand",
            ComponentLimbIk {
                target,
                bend_toward,
                match_rotation: true,
                ..Default::default()
            },
        );
        figure.step(1);
        let bent = figure.at("forearm").y - figure.at("upper arm").y;
        assert!(bent * height > 0.0, "{bent} toward {height}");
        assert_near(figure.at("hand"), vec3(0.5, 1.38, 0.1), 1e-3);
        let scene = figure.runner.scene();
        let hand = scene.world_transform(figure.bones["hand"]).rotation;
        let target = scene.world_transform(object).rotation;
        assert!(hand.angle_to(&target) < 1e-3);
    }
}

/// How far the elbow is bent, in degrees.
fn elbow(figure: &Figure) -> f32 {
    let [upper, middle, end] = ["upper arm", "forearm", "hand"].map(|bone| figure.at(bone));
    (middle - upper).angle(&(end - middle)).to_degrees()
}

#[test]
fn an_elbow_bends_no_further_than_it_may() {
    let mut figure = Figure::person();
    let shoulder = figure.at("upper arm");
    let way = vec3(0.6, -0.2, 0.7).normalize();
    let (near, target) = figure.mark(shoulder + way * 0.1);
    figure.give(
        "hand",
        with(|it: &mut ComponentLimbIk| {
            it.target = target.clone();
            it.max_bend = 90.0;
        }),
    );
    figure.step(1);
    assert!((elbow(&figure) - 90.0).abs() < 0.5, "{}", elbow(&figure));
    assert!((figure.at("hand") - shoulder).normalize().dot(&way) > 0.999);

    // Within the limit the hand is on its target.
    let far = shoulder + way * 0.45;
    let scene = figure.scene();
    scene.set_transform(near, &nalgebra_glm::translation(&far));
    figure.step(1);
    assert_near(figure.at("hand"), far, 1e-3);

    // The straight way to the other side of the shoulder comes too near it, or goes through it.
    for across in [
        vec3(-0.3, 0.0, 0.3),
        vec3(-0.4, 0.0, 0.01),
        vec3(-0.4, 0.0, 0.0),
    ] {
        let scene = figure.scene();
        scene.set_transform(near, &nalgebra_glm::translation(&(shoulder + across)));
        let hand = figure.bones["hand"];
        let mut was: Option<[Vec3; 2]> = None;
        for percent in 0..=100 {
            figure
                .scene()
                .write_component::<ComponentLimbIk, _>(hand, |ik| {
                    ik.weight = percent as f32 / 100.0
                });
            figure.step(1);
            let bend = elbow(&figure);
            assert!(bend < 90.5, "{bend} at {percent} %");
            let at = ["hand", "forearm"].map(|bone| figure.at(bone));
            for (at, was) in at.iter().zip(was.replace(at).unwrap_or(at)) {
                let step = (at - was).norm();
                assert!(step < 0.03, "it jumps by {step} m at {percent} %");
            }
        }
    }
}

#[test]
fn a_wrist_turns_no_further_than_it_may() {
    for (turn, limit) in [(120.0_f32, 70.0), (40.0, 70.0), (120.0, 180.0)] {
        let mut figure = Figure::person();
        let (object, target) = figure.mark(vec3(0.5, 1.38, 0.1));
        figure.give(
            "hand",
            with(|it: &mut ComponentLimbIk| {
                it.target = target;
                it.match_rotation = true;
                it.max_turn = limit;
            }),
        );
        let turned = |figure: &mut Figure| {
            figure.step(1);
            let scene = figure.runner.scene();
            let [hand, forearm] =
                ["hand", "forearm"].map(|it| scene.world_transform(figure.bones[it]).rotation);
            (hand, forearm)
        };
        // Its target is turned from how the forearm holds the hand at rest.
        let (_, forearm) = turned(&mut figure);
        let by = UnitQuaternion::from_axis_angle(&Vec3::z_axis(), turn.to_radians());
        let place =
            Transform::from_components(vec3(0.5, 1.38, 0.1), forearm * by, Vec3::repeat(1.0));
        figure.scene().set_transform(object, &place.matrix());
        let (hand, forearm) = turned(&mut figure);
        let angle = hand.angle_to(&forearm).to_degrees();
        assert!((angle - turn.min(limit)).abs() < 0.5, "{angle} for {turn}");
    }
}

#[test]
fn a_wrist_turns_no_further_on_the_way_to_its_target() {
    for limit in [0.0_f32, 40.0, 70.0] {
        for turn in [0.0_f32, 100.0, 150.0, 180.0, -100.0, -150.0] {
            let mut figure = Figure::person();
            // Far from where the arm is animated, so the forearm turns a lot.
            let place = figure.at("upper arm") + vec3(-0.1, 0.1, 0.4);
            let (object, target) = figure.mark(place);
            let rotation = UnitQuaternion::from_axis_angle(&Vec3::y_axis(), turn.to_radians());
            let to = Transform::from_components(place, rotation, Vec3::repeat(1.0));
            figure.scene().set_transform(object, &to.matrix());
            figure.give(
                "hand",
                with(|it: &mut ComponentLimbIk| {
                    it.target = target;
                    it.match_rotation = true;
                    it.max_turn = limit;
                }),
            );
            let hand = figure.bones["hand"];
            let mut was = None;
            for percent in 0..=100 {
                figure
                    .scene()
                    .write_component::<ComponentLimbIk, _>(hand, |ik| {
                        ik.weight = percent as f32 / 100.0
                    });
                figure.step(1);
                let scene = figure.runner.scene();
                let [hand, forearm] =
                    ["hand", "forearm"].map(|it| scene.world_transform(figure.bones[it]).rotation);
                // The hand is animated as it is at rest, in line with the forearm.
                let angle = hand.angle_to(&forearm).to_degrees();
                assert!(angle < limit + 0.5, "{angle} at {percent} %, limit {limit}");
                let step = was.replace(hand).unwrap_or(hand).angle_to(&hand);
                let step = step.to_degrees();
                assert!(
                    step < 6.0,
                    "it turns by {step} at {percent} %, limit {limit}"
                );
            }
        }
    }
}

#[test]
fn a_limb_bends_at_the_bones_it_is_given() {
    const TWISTED: Bones = &[
        ("upper arm", "", [0.2, 1.4, 0.0]),
        ("forearm", "upper arm", [0.28, 0.0, -0.03]),
        ("twist", "forearm", [0.12, 0.0, 0.0]),
        ("hand", "twist", [0.13, 0.0, 0.03]),
    ];
    let mut figure = Figure::new(TWISTED, &[&[]]);
    let goal = vec3(0.35, 1.2, 0.3);
    let (_, target) = figure.mark(goal);
    let lower = GameObjectRef::new(figure.runner.scene().uuid(figure.bones["forearm"]));
    let twist = figure.runner.scene().transform(figure.bones["twist"]);
    figure.give(
        "hand",
        ComponentLimbIk {
            target,
            lower,
            ..Default::default()
        },
    );
    figure.step(1);
    assert_near(figure.at("hand"), goal, 1e-3);
    let after = figure.runner.scene().transform(figure.bones["twist"]);
    assert!(after.rotation.angle_to(&twist.rotation) < 1e-3);
}

#[test]
fn a_hand_does_not_trail_what_the_other_hand_carries() {
    let mut figure = Figure::person();
    let (goal, target) = figure.mark(vec3(0.1, 1.2, 0.35));
    // The one that holds on comes first in the scene as well as last.
    for (carrier, holder) in [("hand", "other hand"), ("other hand", "hand")] {
        let carrier_bone = figure.bones[carrier];
        let scene = figure.scene();
        let hilt = scene.create(None, Some(carrier_bone));
        scene.set_transform(hilt, &nalgebra_glm::translation(&vec3(0.0, -0.08, 0.0)));
        let hold = GameObjectRef::new(scene.uuid(hilt));
        for (hand, target) in [(carrier, target), (holder, hold)] {
            figure.give(
                hand,
                ComponentLimbIk {
                    target,
                    ..Default::default()
                },
            );
        }
        for frame in 0..5 {
            let place = vec3(0.05 * frame as f32 - 0.1, 1.2, 0.35);
            figure
                .scene()
                .set_transform(goal, &nalgebra_glm::translation(&place));
            figure.step(1);
            let hilt = figure.scene().world_transform(hilt).position;
            assert_near(figure.at(holder), hilt, 1e-3);
        }
    }
}

#[test]
fn a_head_turns_to_its_target_no_further_than_it_may() {
    let mut figure = Figure::person();
    let ahead = vec3(1.0, 2.0, 2.0);
    let (object, target) = figure.mark(ahead);
    figure.give(
        "head",
        with(|it: &mut ComponentLookAtIk| {
            it.target = target;
            it.max_angle = 60.0;
            it.bones_above = 2;
            it.speed = 90.0;
        }),
    );
    figure.step(1);
    let first = turned(&figure, "head");
    assert!((1.0..1.6).contains(&first), "turned {first} in a frame");
    figure.step(60);
    assert!(off_target(&figure, ahead) < 2.0);
    let whole = turned(&figure, "head");
    let neck = turned(&figure, "neck");
    let chest = turned(&figure, "chest");
    assert!((neck - whole * 2.0 / 3.0).abs() < 0.5, "{neck} of {whole}");
    assert!((chest - whole / 3.0).abs() < 0.5, "{chest} of {whole}");

    let behind = nalgebra_glm::translation(&vec3(3.0, 1.6, -2.0));
    figure.scene().set_transform(object, &behind);
    figure.step(120);
    let most = turned(&figure, "head");
    assert!((most - 60.0).abs() < 1.0, "turned {most}");
}

#[test]
fn feet_stand_flat_on_a_slope() {
    for degrees in [-20.0_f32, 20.0] {
        let mut figure = Figure::person();
        let lean = degrees.to_radians();
        figure.floor(Vec3::zeros(), vec3(4.0, 0.5, 4.0), lean);
        figure.stand(&FEET, "hips", |_| {});
        figure.step(60);
        let normal = vec3(-lean.sin(), lean.cos(), 0.0);
        for foot in FEET {
            let (sole, up) = figure.sole(foot);
            assert!(sole.dot(&normal).abs() < 0.005, "{foot} at {sole:?}");
            assert_near(up, normal, 0.01);
        }
    }
}

#[test]
fn toes_do_not_go_into_the_edge_of_a_step() {
    let mut figure = Figure::person();
    figure.floor(Vec3::zeros(), vec3(4.0, 0.5, 4.0), 0.0);
    // It begins between the ankles and the toes.
    figure.floor(vec3(0.0, 0.1, 1.05), vec3(1.0, 0.05, 1.0), 0.0);
    figure.stand(&FEET, "hips", |_| {});
    figure.step(60);
    for foot in FEET {
        let (sole, up) = figure.sole(foot);
        assert!((sole.y - 0.1).abs() < 0.005, "{sole:?}");
        assert_near(up, Vec3::y(), 0.01);
    }
}

#[test]
fn the_hips_go_down_for_a_foot_on_a_lower_step() {
    let mut figure = Figure::person();
    figure.floor(vec3(1.0, 0.0, 0.0), vec3(1.0, 0.5, 2.0), 0.0);
    figure.floor(vec3(-1.0, -0.2, 0.0), vec3(1.0, 0.5, 2.0), 0.0);
    figure.stand(&FEET, "hips", |_| {});
    figure.step(90);
    let (upper, lower) = (figure.sole("foot").0, figure.sole("other foot").0);
    assert!(upper.y.abs() < 0.005, "{upper:?}");
    assert!((lower.y + 0.2).abs() < 0.005, "{lower:?}");
    let hips = figure.at("hips").y;
    assert!((0.75..0.8).contains(&hips), "the hips are at {hips}");
}

/// Lifts the whole leg for the second half of a second.
const STEP: Keys = &[(
    "thigh",
    &[
        (0.0, [0.1, 0.0, 0.0]),
        (0.5, [0.1, 0.0, 0.0]),
        (0.6, [0.1, 0.2, 0.0]),
        (0.9, [0.1, 0.2, 0.0]),
        (1.0, [0.1, 0.0, 0.0]),
    ],
)];

#[test]
fn a_foot_stays_where_it_came_down_until_it_lifts() {
    let mut figure = Figure::new(PERSON, &[STEP]);
    figure.floor(Vec3::zeros(), vec3(4.0, 0.5, 4.0), 0.0);
    figure.stand(&FEET, "hips", |_| {});
    figure.step(2);
    let stood = figure.sole("foot").0;
    let mut place = 0.0;
    for _ in 0..25 {
        place += 0.006;
        figure.move_to(vec3(0.0, 0.0, place));
        figure.step(1);
        assert_near(figure.sole("foot").0, stood, 0.002);
    }
    let mut last = figure.sole("foot").0;
    for _ in 0..20 {
        place += 0.006;
        figure.move_to(vec3(0.0, 0.0, place));
        figure.step(1);
        let now = figure.sole("foot").0;
        assert_near(now, last, 0.09);
        last = now;
    }
    assert!((last.z - place).abs() < 0.01, "{last:?} at {place}");
    assert!((last.y - 0.2).abs() < 0.01, "{last:?}");
}

#[test]
fn a_foot_stands_however_the_body_and_the_frames_are_timed() {
    // The foot goes back in the clip as fast as the body goes forward.
    const SPEED: f64 = 0.8;
    const BACK: Keys = &[("thigh", &[(0.0, [0.1, 0.0, 0.4]), (1.0, [0.1, 0.0, -0.4])])];
    const UNEVEN: &[f64] = &[0.016, 0.040, 0.008, 0.016];
    const FAST: &[f64] = &[1.0 / 144.0];
    /// Where the body is after so many seconds, of which the last frame took the second number.
    type Place = fn(f64, f64) -> f64;
    let cases: [(&str, &[f64], Place); 3] = [
        ("moved before the animator", UNEVEN, |time, _| time),
        ("moved after the animator", UNEVEN, |time, frame| {
            time - frame
        }),
        ("moved by physics", FAST, |time, _| {
            (time * 60.0).floor() / 60.0
        }),
    ];
    for (name, frames, place) in cases {
        let mut figure = Figure::new(PERSON, &[BACK]);
        figure.floor(Vec3::zeros(), vec3(4.0, 0.5, 4.0), 0.0);
        figure.stand(&["foot"], "hips", |_| {});
        let mut time = 0.0;
        let mut stood = None;
        for seconds in frames.iter().cycle() {
            time += seconds;
            let way = place(time, *seconds) * SPEED;
            figure.move_to(vec3(0.0, 0.0, way as f32));
            figure.runner.set_step_seconds(*seconds);
            figure.step(1);
            // At the start it does not know yet how fast the body is.
            if time > 0.05 {
                let now = figure.sole("foot").0.z;
                let stood = *stood.get_or_insert(now);
                assert!((now - stood).abs() < 0.002, "{name}: {now}, not {stood}");
            }
            if time > 0.2 {
                break;
            }
        }
    }
}

#[test]
fn a_foot_bone_at_the_sole_stands_flat() {
    let mut figure = Figure::person();
    // Above the ankle along the ground, as in most skeletons, and not the up of the world.
    let foot = figure.bones["foot"];
    let place = figure.scene().transform(foot).matrix() * nalgebra_glm::rotation(1.2, &Vec3::x());
    figure.scene().set_transform(foot, &place);
    let lean = 0.2_f32;
    figure.floor(vec3(0.0, SOLE, 0.0), vec3(4.0, 0.5, 4.0), lean);
    figure.stand(&FEET, "hips", |ik| {
        ik.sole_height = 0.0;
        ik.lift_height = 0.2;
    });
    figure.step(60);
    let turned = figure.runner.scene().world_transform(foot).rotation
        * nalgebra::UnitQuaternion::from_axis_angle(&Vec3::x_axis(), -1.2);
    assert_near(turned * Vec3::y(), vec3(-lean.sin(), lean.cos(), 0.0), 0.01);
}

#[test]
fn a_foot_that_swings_low_does_not_stand() {
    // Back along the ground for most of a second, and forward again just above it.
    const LOW: Keys = &[(
        "thigh",
        &[
            (0.0, [0.1, 0.0, 0.15]),
            (0.7, [0.1, 0.0, -0.15]),
            (0.75, [0.1, 0.02, -0.15]),
            (0.95, [0.1, 0.02, 0.15]),
            (1.0, [0.1, 0.0, 0.15]),
        ],
    )];
    let mut figure = Figure::new(PERSON, &[LOW]);
    figure.floor(Vec3::zeros(), vec3(4.0, 0.5, 4.0), 0.0);
    figure.stand(&FEET, "hips", |_| {});
    // The body moves as the foot does in the clip, so that the foot stands still on the ground.
    let mut place = 0.0;
    let mut soles = Vec::new();
    for _ in 0..115 {
        place += 0.3 / 0.7 / 60.0;
        figure.move_to(vec3(0.0, 0.0, place));
        figure.step(1);
        soles.push(figure.sole("foot").0.z);
    }
    let moved = |from: usize, to: usize| soles[to] - soles[from];
    assert!(moved(65, 100).abs() < 0.002, "{soles:?}");
    // In the swing it goes along with the clip at once, and does not catch up at the end.
    assert!(moved(105, 111) > 0.1, "{soles:?}");
}

#[test]
fn feet_ignore_what_is_no_ground() {
    let half = vec3(4.0, 0.25, 4.0);
    let animated = |build: &dyn Fn(&mut Figure)| {
        let mut figure = Figure::person();
        build(&mut figure);
        figure.step(30);
        FEET.iter().all(|foot| figure.sole(foot).0.y.abs() < 1e-3)
    };
    let stand = |figure: &mut Figure| figure.stand(&FEET, "hips", |_| {});
    assert!(!animated(&|figure| {
        figure.floor(vec3(0.0, 0.3, 0.0), half, 0.0);
        stand(figure);
    }));
    assert!(
        animated(&|figure| {
            figure.floor(vec3(0.0, 0.5, 0.0), half, 0.0);
            stand(figure);
        }),
        "too high"
    );
    assert!(
        animated(&|figure| {
            figure.floor(vec3(0.0, -0.5, 0.0), half, 0.0);
            stand(figure);
        }),
        "too deep"
    );
    assert!(
        animated(&|figure| {
            let floor = figure.floor(vec3(0.0, 0.3, 0.0), half, 0.0);
            figure
                .scene()
                .write_component::<ComponentCollider, _>(floor, |it| {
                    it.groups = CollisionGroups {
                        memberships: 0b10,
                        ..CollisionGroups::ALL
                    };
                });
            figure.stand(&FEET, "hips", |ik| ik.ground = GroupMask(0b01));
        }),
        "in another group"
    );
    assert!(
        animated(&|figure| {
            let floor = figure.floor(vec3(0.0, 0.3, 0.0), half, 0.0);
            let body = figure.body;
            figure.scene().set_parent(floor, Some(body)).unwrap();
            stand(figure);
        }),
        "of the character itself"
    );
    assert!(
        animated(&|figure| {
            figure.floor(vec3(0.0, 0.3, 0.0), half, 0.0);
            figure.stand(&FEET, "hips", |ik| ik.weight = 0.0);
        }),
        "with no weight"
    );
    assert!(
        animated(&|figure| {
            figure.floor(vec3(0.0, 0.3, 0.0), half, 0.0);
            stand(figure);
            let body = figure.body;
            figure
                .scene()
                .set_component_enabled::<ComponentFootIk>(body, false);
        }),
        "disabled"
    );
}

#[test]
fn four_legs_stand_on_four_heights() {
    let mut figure = Figure::new(DOG, &[&[]]);
    let tops = [0.0, 0.12, -0.1, 0.05];
    for (paw, top) in PAWS.iter().zip(tops) {
        figure.step(1);
        let at = figure.at(paw);
        figure.floor(vec3(at.x, top, at.z), vec3(0.14, 0.2, 0.14), 0.0);
    }
    figure.stand(&PAWS, "rump", |ik| ik.ball_distance = 0.0);
    figure.step(90);
    for (paw, top) in PAWS.iter().zip(tops) {
        let sole = figure.sole(paw).0;
        assert!((sole.y - top).abs() < 0.005, "{paw} at {sole:?} on {top}");
    }
}

#[test]
fn the_animation_never_sees_what_ik_did() {
    const LOW: Keys = &[("chest", &[(0.0, [0.0, 0.3, 0.0])])];
    const HIGH: Keys = &[("chest", &[(0.0, [0.2, 0.5, 0.1])])];
    // Into the transition, which goes on from the pose of the last frames.
    let run = |with_ik: bool| {
        let mut figure = Figure::new(PERSON, &[LOW, HIGH]);
        let (_, target) = figure.mark(vec3(0.3, 1.0, 0.4));
        let limb = ComponentLimbIk {
            target,
            ..Default::default()
        };
        figure.give("hand", limb);
        let look = with(|it: &mut ComponentLookAtIk| {
            it.target = target;
        });
        figure.give("head", look);
        figure.floor(vec3(0.0, 0.1, 0.0), vec3(4.0, 0.05, 4.0), 0.1);
        figure.stand(&FEET, "hips", |_| {});
        let (hand, head, body) = (figure.bones["hand"], figure.bones["head"], figure.body);
        let enable = |figure: &mut Figure, on| {
            let scene = figure.scene();
            scene.set_component_enabled::<ComponentLimbIk>(hand, on);
            scene.set_component_enabled::<ComponentLookAtIk>(head, on);
            scene.set_component_enabled::<ComponentFootIk>(body, on);
        };
        enable(&mut figure, with_ik);
        figure.step(15);
        let corrected = figure.pose();
        enable(&mut figure, false);
        figure.step(1);
        (corrected, figure.pose())
    };
    let ((plain, after), (corrected, after_ik)) = (run(false), run(true));
    assert_ne!(plain["hand"], corrected["hand"]);
    assert_ne!(plain["foot"], corrected["foot"]);
    assert_eq!(after, after_ik);
}

#[test]
fn the_pose_to_edit_has_no_ik() {
    let mut figure = Figure::person();
    let (_, target) = figure.mark(vec3(0.35, 1.2, 0.3));
    let animated = figure.at("hand");
    figure.give(
        "hand",
        ComponentLimbIk {
            target,
            ..Default::default()
        },
    );
    figure.step(1);
    assert!((figure.at("hand") - animated).norm() > 0.1);
    let body = figure.body;
    let scene = figure.scene();
    let registries = scene.registries().clone();
    ComponentAnimator::reset(
        HookTarget::new(body),
        ComponentEventContext {
            registries: &registries,
            scene,
            game_object: body,
        },
    );
    assert_near(figure.at("hand"), animated, 1e-5);
}
