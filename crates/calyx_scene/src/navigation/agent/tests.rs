use super::*;
use crate::assets::mesh::Mesh;
use crate::component::{ComponentRigidBody, RigidBodyType};
use crate::navigation::tests::{cuboid, spawn, spawn_ground, spawn_surface};
use crate::render::{Camera, GizmoOptions};
use crate::test_support::{test_scene, HeadlessSceneRunner};

const START: Vec3 = Vec3::new(-6.0, 0.0, 0.0);
const END: Vec3 = Vec3::new(6.0, 0.0, 0.0);
const SECONDS: f32 = 1.0 / 60.0;

struct Walk {
    runner: HeadlessSceneRunner,
    surface: GameObject,
    agent: GameObject,
}

impl Walk {
    /// An agent at [`START`] on ground from -8 to 8, with what `build` adds.
    fn new(settings: ComponentNavMeshAgent, build: impl FnOnce(&mut Scene)) -> Self {
        let mut scene = test_scene();
        spawn_ground(&mut scene);
        build(&mut scene);
        let surface = spawn_surface(&mut scene, ComponentNavMeshSurface::default());
        let agent = scene.create(None, None);
        scene.set_transform(agent, &nalgebra_glm::translation(&START));
        let reference = GameObjectRef::new(scene.uuid(surface));
        scene.add_component(
            agent,
            ComponentNavMeshAgent {
                surface: reference,
                ..settings
            },
        );
        let mut runner = HeadlessSceneRunner::from_scene(scene);
        runner.set_step_seconds(SECONDS.into());
        Self {
            runner,
            surface,
            agent,
        }
    }

    fn read<R>(&self, read: impl FnOnce(&ComponentNavMeshAgent) -> R) -> R {
        HookTarget::new(self.agent)
            .read(self.runner.scene(), read)
            .unwrap()
    }

    fn write(&mut self, write: impl FnOnce(&mut ComponentNavMeshAgent)) {
        HookTarget::new(self.agent)
            .write(self.runner.scene_mut(), write)
            .unwrap();
    }

    fn send(&mut self, point: Vec3) {
        self.write(|agent| agent.set_destination(point));
    }

    fn state(&self) -> NavMeshAgentState {
        self.read(ComponentNavMeshAgent::state)
    }

    fn transform(&self) -> Transform {
        self.runner.scene().world_transform(self.agent)
    }

    fn position(&self) -> Vec3 {
        self.transform().position
    }

    fn step(&mut self) -> Vec3 {
        self.runner.step();
        self.position()
    }

    /// Steps until the agent stands still, and returns where it was after each
    /// step.
    fn walk(&mut self) -> Vec<Vec3> {
        let mut positions = Vec::new();
        for _ in 0..2000 {
            positions.push(self.step());
            if self.read(|agent| agent.desired_velocity()) == Vec3::zeros() {
                return positions;
            }
        }
        panic!("the agent never stopped, and is at {}", self.position());
    }

    fn move_object(&mut self, object: GameObject, position: Vec3) {
        self.runner
            .scene_mut()
            .set_world_transform(object, nalgebra_glm::translation(&position));
    }
}

/// A wall between [`START`] and [`END`] that leaves a gap at high Z.
fn spawn_wall_with_gap(scene: &mut Scene) {
    spawn(scene, vec3(0.0, 1.5, -2.0), cuboid(vec3(0.5, 1.5, 6.0)));
}

fn assert_near(actual: Vec3, expected: Vec3, distance: f32) {
    assert!(
        (actual - expected).norm() <= distance,
        "{actual} is not at {expected}"
    );
}

#[test]
fn it_goes_around_a_wall_to_its_destination() {
    let mut walk = Walk::new(Default::default(), spawn_wall_with_gap);
    walk.step();
    assert_eq!(walk.state(), NavMeshAgentState::NoDestination);
    assert_near(walk.position(), START, 0.0);

    walk.send(END);
    assert_eq!(walk.state(), NavMeshAgentState::Moving);
    walk.step();
    assert_eq!(walk.state(), NavMeshAgentState::Moving);
    let path: Vec<_> = walk.read(|agent| agent.remaining_path().collect());
    assert!(path.len() > 1, "{path:?}");
    assert_near(*path.last().unwrap(), END, 0.3);

    let positions = walk.walk();
    assert_eq!(walk.state(), NavMeshAgentState::Arrived);
    assert_near(walk.position(), END, 0.01);
    // Never closer to the wall than about its radius.
    for position in positions {
        assert!(
            position.x.abs() > 0.8 || position.z > 4.3,
            "{position} is in the wall"
        );
    }
}

#[test]
fn it_stops_when_told_to() {
    let mut walk = Walk::new(Default::default(), |_| {});
    walk.send(END);
    walk.runner.step_many(60);
    walk.write(ComponentNavMeshAgent::stop);
    let position = walk.position();
    assert_near(walk.step(), position, 0.0);
    assert_eq!(walk.state(), NavMeshAgentState::NoDestination);
    assert_eq!(walk.read(|agent| agent.remaining_path().count()), 0);
    assert_eq!(walk.read(|agent| agent.velocity()), Vec3::zeros());
}

#[test]
fn it_follows_its_target_object() {
    let mut walk = Walk::new(Default::default(), |_| {});
    let scene = walk.runner.scene_mut();
    let target = scene.create(None, None);
    let reference = GameObjectRef::new(scene.uuid(target));
    // Its centre is above the ground, as a character's often is.
    walk.move_object(target, END + vec3(0.0, 1.0, 0.0));
    walk.write(|agent| agent.target = reference);
    walk.walk();
    assert_eq!(walk.state(), NavMeshAgentState::Arrived);
    assert_near(walk.position(), END, 0.01);

    let next = vec3(0.0, 0.0, -5.0);
    walk.move_object(target, next + vec3(0.0, 1.0, 0.0));
    walk.step();
    assert_eq!(walk.state(), NavMeshAgentState::Moving);
    walk.walk();
    assert_near(walk.position(), next, 0.01);

    // A destination takes over from it, also one that it took over from.
    walk.send(START);
    walk.write(|agent| agent.target = GameObjectRef::new(reference.id()));
    walk.walk();
    assert_near(walk.position(), next, 0.01);
    assert_eq!(walk.state(), NavMeshAgentState::Arrived);
    walk.send(START);
    assert_eq!(walk.state(), NavMeshAgentState::Moving);
    walk.walk();
    assert_near(walk.position(), START, 0.01);
}

#[test]
fn beside_the_mesh_it_goes_to_the_mesh_first() {
    let mut walk = Walk::new(Default::default(), |scene| {
        // The agent starts on the wrong side of a wall at the mesh's edge.
        spawn(scene, vec3(7.8, 1.5, 0.0), cuboid(vec3(0.2, 1.5, 4.0)));
    });
    let edge = vec3(7.1, 0.0, 0.0);
    walk.move_object(walk.agent, vec3(11.0, 0.0, 0.0));
    walk.send(vec3(7.9, 0.0, 0.0));
    walk.step();
    assert_eq!(walk.state(), NavMeshAgentState::Moving);
    walk.walk();
    assert_eq!(walk.state(), NavMeshAgentState::Arrived);
    assert_near(walk.position(), edge, 0.3);

    walk.move_object(walk.agent, vec3(11.0, 0.0, 0.0));
    walk.send(vec3(0.0, 0.0, -6.0));
    walk.step();
    let first = walk.read(|agent| agent.remaining_path().next());
    assert_near(first.unwrap(), edge, 0.3);
}

#[test]
fn it_speeds_up_turns_and_slows_down_as_its_settings_say() {
    let settings = ComponentNavMeshAgent {
        speed: 4.0,
        acceleration: 5.0,
        turn_speed: 90.0,
        stopping_distance: 2.0,
        ..Default::default()
    };
    let mut walk = Walk::new(settings, |_| {});
    walk.send(END);
    let facing = |walk: &Walk| walk.transform().rotation * vec3(0.0, 0.0, 1.0);
    let (mut speed, mut top_speed) = (0.0f32, 0.0f32);
    let mut forward = facing(&walk);
    while walk.state() != NavMeshAgentState::Arrived {
        let before = walk.position();
        let after = walk.step();
        let next_speed = (after - before).norm() / SECONDS;
        let remaining = END.x - 2.0 - after.x;
        // The last steps round to the end of the path.
        if remaining > 0.05 {
            let change = (next_speed - speed) / SECONDS;
            assert!((-5.6..5.1).contains(&change), "{change} at {after}");
        }
        assert_near(
            walk.read(|agent| agent.velocity()),
            (after - before) / SECONDS,
            0.01,
        );
        let next_forward = facing(&walk);
        assert!(forward.angle(&next_forward) <= 90f32.to_radians() * SECONDS + 1e-3);
        (speed, forward) = (next_speed, next_forward);
        top_speed = top_speed.max(speed);
    }
    assert!((top_speed - 4.0).abs() < 0.01, "{top_speed}");
    assert_near(walk.position(), END - vec3(2.0, 0.0, 0.0), 0.01);
    assert_near(forward, vec3(1.0, 0.0, 0.0), 0.01);
}

#[test]
fn slow_motion_slows_it_by_the_time_scale_once() {
    let mut walk = Walk::new(Default::default(), |_| {});
    walk.send(END);
    walk.runner.step_many(60);
    walk.runner.resources_mut().time.time_scale = 0.5;
    let before = walk.position();
    let after = walk.step();
    let expected = 3.5 * 0.5 * SECONDS;
    assert!(
        ((after - before).norm() - expected).abs() < 1e-4,
        "{before} to {after}"
    );
}

#[test]
fn it_stays_on_the_ground_on_a_ramp() {
    // The top goes from the ground at -4 to 2 above it at 4.
    let slope = 0.25f32;
    let angle = slope.atan();
    let mut walk = Walk::new(Default::default(), |scene| {
        let ramp = spawn(scene, Vec3::zeros(), cuboid(vec3(6.0, 0.5, 3.0)));
        let rotation = UnitQuaternion::from_axis_angle(&nalgebra::Vector3::z_axis(), angle);
        let center = vec3(0.0, 1.0, 0.0) - rotation * vec3(0.0, 0.5, 0.0);
        let transform = Transform::from_components(center, rotation, vec3(1.0, 1.0, 1.0));
        scene.set_transform(ramp, &transform.matrix());
    });
    walk.send(vec3(4.0, 2.0, 0.0));
    let positions = walk.walk();
    assert_eq!(walk.state(), NavMeshAgentState::Arrived);
    for position in positions {
        let ground = (1.0 + position.x * slope).max(0.0);
        assert!(
            (position.y - ground).abs() < 0.001,
            "{position} not {ground}"
        );
    }
    assert_near(walk.position(), vec3(4.0, 2.0, 0.0), 0.01);
}

#[test]
fn with_move_object_off_other_code_moves_the_object() {
    // The slow one moves less than a centimetre per step.
    for speed in [3.5, 0.5] {
        let settings = ComponentNavMeshAgent {
            speed,
            move_object: false,
            ..Default::default()
        };
        let mut walk = Walk::new(settings, spawn_wall_with_gap);
        walk.send(END);
        walk.runner.step_many(30);
        assert_near(walk.position(), START, 0.0);
        let desired = walk.read(|agent| agent.desired_velocity());
        assert!((desired.norm() - speed).abs() < 0.001, "{desired}");
        assert_eq!(walk.read(|agent| agent.velocity()), Vec3::zeros());

        // Game code that carries the velocity out gets there.
        for _ in 0..(20.0 / speed / SECONDS) as u32 {
            let way = walk.read(|agent| agent.desired_velocity()) * SECONDS;
            walk.move_object(walk.agent, walk.position() + way);
            walk.runner.step();
        }
        assert_eq!(walk.state(), NavMeshAgentState::Arrived, "{speed}");
        assert_near(walk.position(), END, 0.05);
    }
}

#[test]
fn it_plans_again_when_it_is_moved_and_when_the_mesh_is_new() {
    let mut walk = Walk::new(Default::default(), |_| {});
    walk.send(END);
    walk.runner.step_many(30);
    walk.move_object(walk.agent, vec3(6.0, 0.0, -6.0));
    walk.step();
    let first = walk.read(|agent| agent.remaining_path().next());
    assert_near(first.unwrap(), END, 0.3);

    walk.move_object(walk.agent, START);
    walk.step();
    assert_eq!(walk.read(|agent| agent.remaining_path().count()), 1);
    let surface = walk.surface;
    let scene = walk.runner.scene_mut();
    spawn_wall_with_gap(scene);
    scene.remove_component::<ComponentNavMeshSurface>(surface);
    scene.prepare();
    scene.add_component(surface, ComponentNavMeshSurface::default());
    walk.step();
    assert!(walk.read(|agent| agent.remaining_path().count()) > 1);
}

#[test]
fn it_goes_as_near_as_it_can_to_a_target_it_cannot_reach() {
    let mut walk = Walk::new(Default::default(), |scene| {
        spawn(scene, vec3(0.0, 1.5, 0.0), cuboid(vec3(0.5, 1.5, 8.0)));
    });
    walk.send(END);
    walk.walk();
    assert_eq!(walk.state(), NavMeshAgentState::Partial);
    assert_near(walk.position(), vec3(-1.0, 0.0, 0.0), 0.3);
}

#[test]
fn without_a_mesh_it_stays_where_it_is() {
    let mut walk = Walk::new(Default::default(), |_| {});
    walk.write(|agent| agent.surface = Default::default());
    walk.send(END);
    assert_near(walk.step(), START, 0.0);
    assert_eq!(walk.state(), NavMeshAgentState::Partial);
}

#[test]
fn it_moves_an_object_with_a_kinematic_body_and_a_collider() {
    let mut walk = Walk::new(Default::default(), spawn_wall_with_gap);
    let agent = walk.agent;
    let scene = walk.runner.scene_mut();
    scene.add_component(
        agent,
        ComponentRigidBody {
            ty: RigidBodyType::KinematicPositionBased,
            ..Default::default()
        },
    );
    scene.add_component(agent, cuboid(vec3(0.4, 1.0, 0.4)));
    walk.send(END);
    let positions = walk.walk();
    assert_near(walk.position(), END, 0.01);
    assert!(positions.iter().all(|position| position.y.abs() < 0.001));
}

#[test]
fn the_same_scene_gives_the_same_positions() {
    let run = || {
        let mut walk = Walk::new(Default::default(), spawn_wall_with_gap);
        walk.send(END);
        walk.walk()
    };
    assert_eq!(run(), run());
}

/// The ends of the lines that the agent's gizmo draws.
fn drawn(walk: &Walk, nav_agents: bool) -> Vec<Vec3> {
    let camera = Camera::default();
    let camera_transform = Transform::from_xyz(0.0, 20.0, 0.0);
    let (mut circles, mut cubes) = (Vec::new(), Vec::new());
    let (mut lines, mut points, mut icons) = (Mesh::new(), Mesh::new(), Mesh::new());
    let mut gizmos = Gizmos {
        camera: &camera,
        camera_transform: &camera_transform,
        viewport_size: [1920.0, 1080.0],
        options: GizmoOptions {
            nav_agents,
            ..Default::default()
        },
        object_id: 0,
        color: vec4(1.0, 1.0, 1.0, 1.0),
        opacity: 1.0,
        depth_test_enabled: true,
        circle_list: &mut circles,
        cube_list: &mut cubes,
        lines_mesh: &mut lines,
        points_mesh: &mut points,
        icons_mesh: &mut icons,
    };
    let scene = walk.runner.scene();
    let ctx = ComponentReadContext {
        registries: scene.registries(),
        scene,
        game_object: walk.agent,
    };
    ComponentNavMeshAgent::draw_gizmos(HookTarget::new(walk.agent), ctx, &mut gizmos);
    assert_eq!(circles.is_empty(), lines.vertices.is_empty());
    lines.vertices
}

#[test]
fn the_gizmo_draws_the_target_the_path_and_both_velocities() {
    // A bump in the way that the agent walks over.
    let mut walk = Walk::new(Default::default(), |scene| {
        spawn(scene, vec3(0.0, 0.1, 0.0), cuboid(vec3(1.0, 0.1, 8.0)));
    });
    walk.step();
    assert!(drawn(&walk, true).is_empty());
    walk.send(END);
    walk.runner.step_many(10);
    assert!(drawn(&walk, false).is_empty());

    let ends = drawn(&walk, true);
    let position = walk.position();
    let (target, rest) = ends.split_at(2);
    assert_near(target[0], END, 0.0);
    let (path, arrows) = rest.split_at(rest.len() - 12);
    assert_near(path[0], position, 0.11);
    assert_near(*path.last().unwrap(), END, 0.3);
    let on_bump = path.iter().filter(|point| point.x.abs() < 0.9);
    assert!(on_bump.clone().count() > 2);
    assert!(on_bump.clone().all(|point| (point.y - 0.3).abs() < 0.01));
    let desired = walk.read(|agent| agent.desired_velocity());
    let velocity = walk.read(|agent| agent.velocity());
    assert_near(arrows[1] - arrows[0], desired, 0.001);
    assert_near(arrows[7] - arrows[6], velocity, 0.001);
}
