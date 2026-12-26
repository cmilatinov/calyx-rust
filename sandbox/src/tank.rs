//! The player's tank controller: it reads input each frame and composes the
//! hull ([`crate::hull`]), the camera, the crosshair, the turret
//! ([`crate::turret`]) and firing rounds ([`crate::projectile`]), counting
//! ammo, cooldown and reload.

use crate::drive_surface::aimed_surface_point;
use crate::hull::{hull_tilt, level_rotation, update_hull};
use crate::projectile::{shot_direction, spawn_round, ComponentProjectile};
use crate::session::ComponentRemoteTank;
use crate::spawn::ComponentRespawnState;
use crate::tank_camera::{cursor_ray, ground_intersection, update_tank_camera};
use crate::tank_input::TankInput;
use crate::turret::update_turret;
use crate::vision::flatten_xz;
use calyx_engine::component::{
    component, ComponentEventContext, ComponentStart, ComponentUpdate, HookTarget,
};
use calyx_engine::core::TimeType;
use calyx_engine::input::Input;
use calyx_engine::math::Transform;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, GameObjectRef, Scene};
use nalgebra::UnitQuaternion;
use nalgebra_glm::Vec3;

#[component(uuid = "21b467c0-9409-4a7f-b750-418809609eb1", hooks(Start, Update))]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Tank Controller")]
#[serde(default)]
pub struct ComponentTankController {
    pub turret: GameObjectRef,
    pub barrel: GameObjectRef,
    pub camera: GameObjectRef,
    pub crosshair: GameObjectRef,
    /// Top forward speed, in metres per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub move_speed: f32,
    /// Top reverse speed, in metres per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub reverse_speed: f32,
    /// How fast throttle speeds the hull up towards its top speed, in metres
    /// per second squared.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub acceleration: f32,
    /// How fast throttle against the hull's motion slows it down, in metres
    /// per second squared.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub braking: f32,
    /// How fast the hull coasts to a stop with no throttle, in metres per
    /// second squared.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub friction: f32,
    /// Hull turn rate, in radians per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub hull_turn_speed: f32,
    /// Fastest the turret turns towards the cursor, in radians per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub turret_turn_speed: f32,
    /// How far the tank sees, in metres, lending its sight to its side's fog
    /// of war; cover still blocks it.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub vision_range: f32,
    pub projectile_speed: f32,
    pub projectile_damage: f32,
    pub projectile_lifetime: f32,
    pub projectile_radius: f32,
    pub muzzle_offset: f32,
    pub max_ammo: u32,
    pub ammo: u32,
    pub fire_cooldown: f32,
    pub reload_duration: f32,
    #[serde(skip)]
    #[reflect_skip]
    pub fire_cooldown_remaining: f32,
    #[serde(skip)]
    #[reflect_skip]
    pub reload_remaining: f32,
    /// Signed forward speed of the hull, in metres per second.
    #[serde(skip)]
    #[reflect_skip]
    pub speed: f32,
    /// How many inputs the local player sent the host.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) inputs_sent: u32,
}

impl Default for ComponentTankController {
    fn default() -> Self {
        Self {
            turret: Default::default(),
            barrel: Default::default(),
            camera: Default::default(),
            crosshair: Default::default(),
            move_speed: 7.0,
            reverse_speed: 4.5,
            acceleration: 18.0,
            braking: 28.0,
            friction: 14.0,
            hull_turn_speed: 2.8,
            turret_turn_speed: 12.0,
            vision_range: 15.0,
            projectile_speed: 28.0,
            projectile_damage: 35.0,
            projectile_lifetime: 2.0,
            projectile_radius: 0.18,
            muzzle_offset: 1.0,
            max_ammo: 6,
            ammo: 6,
            fire_cooldown: 0.35,
            reload_duration: 1.4,
            fire_cooldown_remaining: 0.0,
            reload_remaining: 0.0,
            speed: 0.0,
            inputs_sent: 0,
        }
    }
}

impl ComponentTankController {
    /// How far the reload under way has come, from 0 to 1, or `None` while a
    /// round is loaded.
    pub fn reload_progress(&self) -> Option<f32> {
        (is_reloading(self) && self.max_ammo > 0).then(|| {
            let duration = self.reload_duration.max(f32::EPSILON);
            (1.0 - self.reload_remaining / duration).clamp(0.0, 1.0)
        })
    }
}

impl ComponentStart for ComponentTankController {
    fn start(_this: HookTarget<Self>, ctx: ComponentEventContext) {
        // Tanks print their treads into the terrain they drive on.
        crate::track_marks::attach(ctx.scene);
    }
}

impl ComponentUpdate for ComponentTankController {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        input: &Input,
    ) {
        let previous_tank_transform = scene.world_transform(game_object);
        let following = crate::session::follows_host(scene);
        // Local input drives only the local player's tank.
        if scene.has::<ComponentRemoteTank>(game_object) {
            if following {
                crate::session::show_host_tank(scene, game_object);
            }
            return;
        }
        if following {
            let Some(replay) = crate::session::correct_own_tank(scene, game_object) else {
                // It waits for the host to give it a place.
                return;
            };
            replay_inputs(scene, game_object, replay);
        }
        let Some(mut controller) = this.read(scene, |component| *component) else {
            return;
        };

        if is_halted(scene, game_object) {
            let _ = this.write(scene, |component| {
                component.speed = 0.0;
            });
            return;
        }

        let dt = resources.time.delta_time();
        // PROTOTYPE (#610): a tank with a prototype knockout meter may be
        // knocked down, hooked, frozen by a hit or driven by a dummy or bot
        // instead of the player. Tanks without those components always take
        // the player's input.
        let simulated = |throttle, steer, aim_point| TankInput {
            number: 0,
            duration: dt,
            throttle,
            steer,
            aim_point,
            fire: false,
        };
        match crate::poise::tank_control(scene, game_object) {
            crate::poise::TankControl::Player => {}
            crate::poise::TankControl::Locked { camera_focus } => {
                // Tumbling, hooked or frozen: no input, but the camera keeps
                // up.
                let mut focus = previous_tank_transform;
                focus.position = camera_focus;
                update_camera(scene, input, dt, &controller, &focus, &focus);
                crate::poise::shake_camera(scene, game_object, controller.camera);
                crate::poise::drive::stop(scene, game_object);
                let _ = this.write(scene, |component| component.speed = 0.0);
                return;
            }
            crate::poise::TankControl::Dummy { throttle, steer } => {
                let moves = simulated(throttle, steer, None);
                update_hull(scene, game_object, &moves, &mut controller);
                let _ = this.write(scene, |component| component.speed = controller.speed);
                return;
            }
            crate::poise::TankControl::Bot {
                throttle,
                steer,
                way,
                aim,
                fire,
            } => {
                let moves = simulated(throttle, steer, Some(aim));
                let tank_transform =
                    crate::poise::drive::drive(scene, game_object, way, dt, &mut controller)
                        .unwrap_or_else(|| {
                            update_hull(scene, game_object, &moves, &mut controller)
                        });
                update_turret(
                    scene,
                    &moves,
                    &controller,
                    &previous_tank_transform,
                    &tank_transform,
                );
                crate::poise::guns::fire(scene, game_object, fire, Some(aim), dt);
                let _ = this.write(scene, |component| component.speed = controller.speed);
                return;
            }
        }
        let mut tank_input = TankInput::from_controls(input, dt);
        let start = scene.world_transform(game_object);
        // PROTOTYPE (#610): a tank with quick driving goes where the keys point.
        let keys = crate::poise::drive::keys(input);
        let tank_transform =
            crate::poise::drive::drive(scene, game_object, keys, dt, &mut controller)
                .unwrap_or_else(|| update_hull(scene, game_object, &tank_input, &mut controller));
        // Follow with the camera first, so the cursor aims through the view
        // this frame draws.
        update_camera(
            scene,
            input,
            tank_input.duration,
            &controller,
            &previous_tank_transform,
            &tank_transform,
        );
        // PROTOTYPE (#610): hits shake a prototype tank's camera.
        crate::poise::shake_camera(scene, game_object, controller.camera);
        tank_input.aim_point =
            cursor_aim_point(scene, input, &controller, tank_transform.position.y);
        update_crosshair(scene, &controller, tank_input.aim_point);
        if following {
            tank_input.number = controller.inputs_sent.wrapping_add(1);
        }
        // PROTOTYPE (#610): a tank with the prototype's guns fires those.
        let trigger = tank_input.fire;
        if scene.has::<crate::poise::guns::ComponentTankGuns>(game_object) {
            tank_input.fire = false;
        }
        let fired = aim_and_fire(
            scene,
            game_object,
            &tank_input,
            &mut controller,
            &start,
            &tank_transform,
            true,
        );
        crate::poise::guns::fire(scene, game_object, trigger, tank_input.aim_point, dt);
        keep_controller(scene, game_object, &controller);
        refresh_moved(scene, game_object, &start);
        if following {
            // The host drives this tank too, by the same inputs.
            let _ = this.write(scene, |component| {
                component.inputs_sent = tank_input.number;
            });
            crate::session::remember_prediction(scene, game_object, tank_input);
            if fired {
                crate::session::remember_shot(scene, tank_input.number);
            }
            resources.network.send(tank_input);
        }
    }
}

/// Whether `tank` has to stand still. A dead or respawning tank comes back at
/// rest, and every tank stops outside play and once the match is over.
pub(crate) fn is_halted(scene: &Scene, tank: GameObject) -> bool {
    crate::game_state::combat_paused(scene)
        || scene
            .read_component::<ComponentRespawnState, _, _>(tank, |state| state.is_gameplay_locked())
            .unwrap_or(false)
}

/// Drives `tank` by `inputs`, one step each. Its ammo, cooldown and reload
/// here decide whether it fires.
pub(crate) fn drive_tank(scene: &mut Scene, tank: GameObject, inputs: &[TankInput]) {
    let start = scene.world_transform(tank);
    if is_halted(scene, tank) {
        let _ = scene.write_component::<ComponentTankController, _>(tank, |controller| {
            controller.speed = 0.0;
        });
        return;
    }
    for input in inputs {
        drive_step(scene, tank, input);
    }
    refresh_moved(scene, tank, &start);
}

/// Simulates `inputs` again from where the host has the local player's
/// `tank`.
fn replay_inputs(scene: &mut Scene, tank: GameObject, inputs: Vec<TankInput>) {
    if inputs.is_empty() {
        return;
    }
    let start = scene.world_transform(tank);
    let halted = is_halted(scene, tank);
    for input in inputs {
        if !halted {
            drive_step(scene, tank, &input);
        }
        crate::session::remember_prediction(scene, tank, input);
    }
    refresh_moved(scene, tank, &start);
}

fn drive_step(scene: &mut Scene, tank: GameObject, input: &TankInput) {
    let Some(mut controller) =
        scene.read_component::<ComponentTankController, _, _>(tank, |component| *component)
    else {
        return;
    };
    let previous = scene.world_transform(tank);
    let current = update_hull(scene, tank, input, &mut controller);
    // On a client this step was shown before, or the host will tell of its
    // shot.
    let shows_round = !crate::session::follows_host(scene);
    aim_and_fire(
        scene,
        tank,
        input,
        &mut controller,
        &previous,
        &current,
        shows_round,
    );
    keep_controller(scene, tank, &controller);
}

/// Keeps what a step changed in `controller`.
fn keep_controller(scene: &mut Scene, tank: GameObject, controller: &ComponentTankController) {
    let _ = scene.write_component::<ComponentTankController, _>(tank, |component| {
        component.fire_cooldown_remaining = controller.fire_cooldown_remaining;
        component.reload_remaining = controller.reload_remaining;
        component.ammo = controller.ammo;
        component.speed = controller.speed;
    });
}

/// Moving from `start` changes what `tank` sees, or whether it is seen.
fn refresh_moved(scene: &mut Scene, tank: GameObject, start: &Transform) {
    if scene.world_transform(tank).position != start.position {
        crate::vision::refresh(scene, &[tank]);
    }
}

/// Turns the turret and works the gun as `input` asks, once [`update_hull`]
/// has moved the tank from `previous_tank_transform` to `tank_transform`.
/// Returns whether it fired. Without `shows_round` a shot only counts.
fn aim_and_fire(
    scene: &mut calyx_engine::scene::Scene,
    tank: calyx_engine::scene::GameObject,
    input: &TankInput,
    controller: &mut ComponentTankController,
    previous_tank_transform: &Transform,
    tank_transform: &Transform,
    shows_round: bool,
) -> bool {
    update_turret(
        scene,
        input,
        controller,
        previous_tank_transform,
        tank_transform,
    );
    update_shooting(scene, tank, input, controller, tank_transform, shows_round)
}

fn update_crosshair(
    scene: &mut calyx_engine::scene::Scene,
    controller: &ComponentTankController,
    aim_point: Option<Vec3>,
) {
    let Some(crosshair_object) = controller.crosshair.game_object(scene) else {
        return;
    };
    let Some(aim_point) = aim_point else {
        return;
    };

    let mut transform = scene.world_transform(crosshair_object);
    transform.position = aim_point;
    scene.set_world_transform(crosshair_object, transform.matrix());
}

fn update_camera(
    scene: &mut calyx_engine::scene::Scene,
    input: &Input,
    dt: TimeType,
    controller: &ComponentTankController,
    previous_tank_transform: &Transform,
    tank_transform: &Transform,
) {
    let Some(camera_object) = controller.camera.game_object(scene) else {
        return;
    };
    if update_tank_camera(scene, camera_object, input, dt, tank_transform.position) {
        return;
    }

    // A camera without a rig keeps its offset from the tank.
    let mut camera_transform = scene.world_transform(camera_object);
    follow_camera_xz(
        &mut camera_transform,
        previous_tank_transform,
        tank_transform,
    );
    scene.set_world_transform(camera_object, camera_transform.matrix());
}

fn update_shooting(
    scene: &mut calyx_engine::scene::Scene,
    tank: calyx_engine::scene::GameObject,
    input: &TankInput,
    controller: &mut ComponentTankController,
    tank_transform: &Transform,
    shows_round: bool,
) -> bool {
    controller.fire_cooldown_remaining =
        advance_fire_cooldown(controller.fire_cooldown_remaining, input.duration);
    advance_reload(controller, input.duration);
    if is_reloading(controller) {
        return false;
    }
    if !can_fire(
        input.fire,
        controller.fire_cooldown_remaining,
        controller.ammo,
    ) {
        return false;
    }

    let fired = !shows_round || spawn_projectile(scene, tank, controller, tank_transform, input);
    if fired {
        controller.ammo = controller.ammo.saturating_sub(1);
        controller.fire_cooldown_remaining = controller.fire_cooldown;
        if controller.ammo == 0 {
            controller.reload_remaining = controller.reload_duration;
        }
    }
    fired
}

fn advance_fire_cooldown(remaining: f32, dt: f32) -> f32 {
    (remaining - dt).max(0.0)
}

fn advance_reload(controller: &mut ComponentTankController, dt: f32) {
    if controller.max_ammo == 0 {
        controller.ammo = 0;
        controller.reload_remaining = 0.0;
        return;
    }

    controller.ammo = controller.ammo.min(controller.max_ammo);
    if controller.ammo > 0 {
        controller.reload_remaining = 0.0;
        return;
    }

    if controller.reload_remaining <= f32::EPSILON {
        controller.ammo = controller.max_ammo;
        return;
    }

    controller.reload_remaining = (controller.reload_remaining - dt.max(0.0)).max(0.0);
    if controller.reload_remaining <= f32::EPSILON {
        controller.ammo = controller.max_ammo;
    }
}

fn is_reloading(controller: &ComponentTankController) -> bool {
    controller.ammo == 0
}

fn can_fire(shoot_pressed: bool, cooldown_remaining: f32, ammo: u32) -> bool {
    shoot_pressed && cooldown_remaining <= f32::EPSILON && ammo > 0
}

fn spawn_projectile(
    scene: &mut calyx_engine::scene::Scene,
    tank: calyx_engine::scene::GameObject,
    controller: &ComponentTankController,
    tank_transform: &Transform,
    input: &TankInput,
) -> bool {
    let Some(barrel_object) = controller.barrel.game_object(scene) else {
        return false;
    };

    let barrel_transform = scene.world_transform(barrel_object);
    let heading = flatten_xz(barrel_transform.forward());
    if heading.magnitude_squared() <= f32::EPSILON {
        return false;
    }
    // The round leaves the barrel's tip, which tilts with the hull on a slope.
    let tilt = hull_tilt(&tank_transform.rotation).map_or_else(UnitQuaternion::identity, |tilt| {
        level_rotation(&tank_transform.rotation)
            * tilt
            * level_rotation(&tank_transform.rotation).inverse()
    });
    let muzzle = barrel_transform.position + tilt * heading * controller.muzzle_offset;
    let gun_height = muzzle.y - tank_transform.position.y;
    let direction = shot_direction(muzzle, heading, gun_height, input.aim_point);

    spawn_round(
        scene,
        muzzle,
        UnitQuaternion::rotation_between(&heading, &direction)
            .unwrap_or_else(UnitQuaternion::identity)
            * barrel_transform.rotation,
        ComponentProjectile {
            direction,
            speed: controller.projectile_speed,
            damage: controller.projectile_damage,
            lifetime_remaining: controller.projectile_lifetime,
            radius: controller.projectile_radius,
            shooter: GameObjectRef::new(scene.uuid(tank)),
            input: input.number,
            ..Default::default()
        },
    );
    true
}

fn follow_camera_xz(
    camera_transform: &mut Transform,
    previous_tank_transform: &Transform,
    tank_transform: &Transform,
) {
    let tank_delta = tank_transform.position - previous_tank_transform.position;
    camera_transform.position.x += tank_delta.x;
    camera_transform.position.z += tank_delta.z;
}

/// The point the player aims at: the first drive surface under the cursor,
/// or, without one, the cursor's point on the level of the tank's ground.
fn cursor_aim_point(
    scene: &calyx_engine::scene::Scene,
    input: &Input,
    controller: &ComponentTankController,
    ground_y: f32,
) -> Option<Vec3> {
    let camera_object = controller.camera.game_object(scene)?;
    let camera_transform = scene.world_transform(camera_object);
    let ray = cursor_ray(scene, input, camera_object, &camera_transform)?;
    aimed_surface_point(scene, &ray).or_else(|| ground_intersection(&ray, ground_y))
}

#[cfg(test)]
mod tests;
