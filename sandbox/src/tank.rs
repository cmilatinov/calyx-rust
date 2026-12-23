//! The player's tank controller: it reads input each frame and composes the
//! hull ([`crate::hull`]), the camera, the crosshair, the turret
//! ([`crate::turret`]) and firing rounds ([`crate::projectile`]), counting
//! ammo, cooldown and reload.

use crate::drive_surface::aimed_surface_point;
use crate::hull::{hull_tilt, level_rotation, update_hull};
use crate::projectile::{shot_direction, spawn_round, ComponentProjectile};
use crate::spawn::ComponentRespawnState;
use crate::tank_camera::{cursor_ray, ground_intersection, update_tank_camera};
use crate::turret::update_turret;
use crate::vision::flatten_xz;
use calyx_engine::component::{
    component, ComponentEventContext, ComponentStart, ComponentUpdate, HookTarget,
};
use calyx_engine::core::TimeType;
use calyx_engine::input::Input;
use calyx_engine::math::Transform;
use calyx_engine::resource::Resources;
use calyx_engine::scene::GameObjectRef;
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
        let Some(mut controller) = this.read(scene, |component| *component) else {
            return;
        };

        if crate::game_state::combat_paused(scene)
            || scene
                .read_component::<ComponentRespawnState, _, _>(game_object, |state| {
                    state.is_gameplay_locked()
                })
                .unwrap_or(false)
        {
            // A dead or respawning tank comes back at rest, and every tank
            // stops outside play and once the match is over.
            let _ = this.write(scene, |component| {
                component.speed = 0.0;
            });
            return;
        }

        let dt = resources.time.delta_time();
        let previous_tank_transform = scene.world_transform(game_object);
        // PROTOTYPE (#610): a tank with a prototype knockout meter may be
        // knocked down, hooked, frozen by a hit or driven by a dummy or bot
        // instead of the player. Tanks without those components always take
        // the player's input.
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
                update_hull(scene, game_object, throttle, steer, dt, &mut controller);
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
                let tank_transform =
                    crate::poise::drive::drive(scene, game_object, way, dt, &mut controller)
                        .unwrap_or_else(|| {
                            update_hull(scene, game_object, throttle, steer, dt, &mut controller)
                        });
                update_turret(
                    scene,
                    dt,
                    &controller,
                    &previous_tank_transform,
                    &tank_transform,
                    Some(aim),
                );
                crate::poise::guns::fire(scene, game_object, fire, Some(aim), dt);
                let _ = this.write(scene, |component| component.speed = controller.speed);
                return;
            }
        }
        // PROTOTYPE (#610): a tank with quick driving goes where the keys point.
        let keys = crate::poise::drive::keys(input);
        let tank_transform =
            crate::poise::drive::drive(scene, game_object, keys, dt, &mut controller)
                .unwrap_or_else(|| {
                    update_hull(
                        scene,
                        game_object,
                        input.axis("move_forward"),
                        input.axis("move_right"),
                        dt,
                        &mut controller,
                    )
                });
        // Follow with the camera first, so the cursor aims through the view
        // this frame draws.
        update_camera(
            scene,
            input,
            dt,
            &controller,
            &previous_tank_transform,
            &tank_transform,
        );
        // PROTOTYPE (#610): hits shake a prototype tank's camera.
        crate::poise::shake_camera(scene, game_object, controller.camera);
        let aim_point = cursor_aim_point(scene, input, &controller, tank_transform.position.y);
        update_crosshair(scene, &controller, aim_point);
        update_turret(
            scene,
            dt,
            &controller,
            &previous_tank_transform,
            &tank_transform,
            aim_point,
        );
        // PROTOTYPE (#610): a tank with the prototype's guns fires those.
        let shoot = input.action("shoot").pressed();
        if !crate::poise::guns::fire(scene, game_object, shoot, aim_point, dt) {
            update_shooting(
                scene,
                game_object,
                shoot,
                dt,
                &mut controller,
                &tank_transform,
                aim_point,
            );
        }
        let _ = this.write(scene, |component| {
            component.fire_cooldown_remaining = controller.fire_cooldown_remaining;
            component.reload_remaining = controller.reload_remaining;
            component.ammo = controller.ammo;
            component.speed = controller.speed;
        });
        if tank_transform.position != previous_tank_transform.position {
            // Moving changes what this tank sees, or whether it is seen.
            crate::vision::refresh(scene, &[game_object]);
        }
    }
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
    shoot_pressed: bool,
    dt: TimeType,
    controller: &mut ComponentTankController,
    tank_transform: &Transform,
    aim_point: Option<Vec3>,
) {
    controller.fire_cooldown_remaining =
        advance_fire_cooldown(controller.fire_cooldown_remaining, dt);
    advance_reload(controller, dt);
    if is_reloading(controller) {
        return;
    }
    if !can_fire(
        shoot_pressed,
        controller.fire_cooldown_remaining,
        controller.ammo,
    ) {
        return;
    }

    if spawn_projectile(scene, tank, controller, tank_transform, aim_point) {
        controller.ammo = controller.ammo.saturating_sub(1);
        controller.fire_cooldown_remaining = controller.fire_cooldown;
        if controller.ammo == 0 {
            controller.reload_remaining = controller.reload_duration;
        }
    }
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
    aim_point: Option<Vec3>,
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
    let direction = shot_direction(muzzle, heading, gun_height, aim_point);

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
