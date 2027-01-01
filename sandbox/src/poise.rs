//! PROTOTYPE (#610): a Smash-style knockout meter, physics knockdowns and
//! ring-outs, abilities and guns, played as team domination in
//! `assets/game/scenes/knockout.cxscene`, to judge whether knocking tanks
//! around is fun.
//! Nothing here is production code: remove it, or rebuild it properly, once
//! play-testing has decided.
//!
//! Everything is gated on the prototype's own components, so the arena and
//! the main game flow never meet it:
//!
//! - [`ComponentKnockout`] is a tank's knockout meter. Every hit adds to its
//!   percentage, which never caps, and knocks the tank back exponentially
//!   harder the higher it is. A hard enough hit launches the tank: its rigid
//!   body turns dynamic and tumbles, the player can steer it a little, and
//!   once it is back on the ground it rights itself and is briefly immune to
//!   launches. A tank that falls past the kill height or into a
//!   [`ComponentKnockoutZone`] is knocked out: it respawns at its start at
//!   0%, invulnerable for a moment.
//! - [`ComponentTankGuns`](guns::ComponentTankGuns) replaces its cannon with
//!   four guns, two of them from [`pickups`].
//! - [`ComponentTankPowerups`](powerups::ComponentTankPowerups) holds the
//!   powerups it took from [`pickups`].
//! - [`ComponentTankAbilities`](abilities::ComponentTankAbilities) gives it
//!   the spring boot, the hook, a dodge that is a recovery boost in the air,
//!   an anchor, bumper mines and the gravity [`well`].
//! - [`ComponentTankGadgets`](gadgets::ComponentTankGadgets) gives the player
//!   a swap orb, a bounce pad, a ground slam, a wall, a tether and a sticky
//!   bomb.
//! - [`ComponentQuickDrive`](drive::ComponentQuickDrive) moves it the way the
//!   keys point on the screen, and gives it a second dodge.
//! - [`ComponentDummyDriver`] drives a tank without input: a loop, not at
//!   all, or a [`bot`] that fights and captures.
//! - [`breakable`] holds the props that shots and thrown tanks break.
//! - [`domination`] holds the capture zones and the score. [`nav`] is where
//!   its bots can drive.
//! - [`ComponentPoiseHud`](hud::ComponentPoiseHud) draws all of it.
//!
//! The tank controller asks [`tank_control`] who drives and [`guns::fire`]
//! to shoot; both answer as before for a tank without these components.

pub mod abilities;
pub mod bot;
pub mod breakable;
pub mod domination;
pub mod drive;
pub mod gadgets;
pub mod guns;
pub mod hud;
pub mod loadout;
pub mod logic;
pub(crate) mod nav;
pub mod pickups;
pub mod powerups;
pub mod tally;
pub mod well;

use crate::combat_vfx::ComponentCombatEffectLifetime;
use crate::hull::{hull_obstacles, level_rotation, rotation_yaw, sweep_hull};
use crate::vision::{flatten_xz, ground, tank_vision, Flight};
use calyx_engine::component::{
    component, ColliderShape, ComponentCollider, ComponentEventContext, ComponentID,
    ComponentRigidBody, ComponentTransform, ComponentUpdate, HookTarget, RigidBodyType,
};
use calyx_engine::input::Input;
use calyx_engine::math::Transform;
use calyx_engine::physics::PhysicsQuery;
use calyx_engine::reflect::Reflect;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, GameObjectRef, Scene};
use calyx_engine::utils::TypeUuid;
use guns::{ComponentTankGuns, Gun};
use logic::{
    bounce, knockback_speed, slam_damage, Evade, MeterState, MeterTuning, Reaction, Stance,
    Transition,
};
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec3, Vec3};
use serde::{Deserialize, Serialize};

/// This far out, a tank has left the map whatever its height.
const LOST_BEYOND: f32 = 150.0;
/// The height of a tank's hull centre above its tracks.
const HULL_CENTER_HEIGHT: f32 = 0.9;
/// A tumbling tank whose hull centre is this near the ground can right
/// itself.
const GROUNDED_HEIGHT: f32 = 1.7;
/// How far a slam into a wall shakes cameras, in metres.
const SLAM_SHAKE_RANGE: f32 = 16.0;
/// Touches of a wall closer together than this are one contact, in seconds.
const WALL_CONTACT_GAP: f32 = 0.25;
/// The name of the child that holds a prototype tank's model.
const MODEL_NAME: &str = "Model";
/// How often an invulnerable tank blinks, per second.
const BLINK_RATE: f32 = 8.0;

/// PROTOTYPE (#610). A tank's knockout meter, which replaces its health in
/// the prototype scene, and every tuning value of hits, launches,
/// knockouts and respawns.
#[component(uuid = "f302e8ac-c334-46dd-8339-6a7d878dc8e8", hooks(Update))]
#[derive(Clone)]
#[reflect_attr(name = "Knockout Meter (prototype)")]
#[serde(default)]
pub struct ComponentKnockout {
    /// The team it plays for; teammates cannot hurt or move each other. 0 is
    /// nobody's.
    pub team: u32,
    /// The percent it starts and respawns at.
    #[reflect_attr(min = 0.0, speed = 1.0)]
    pub start_percent: f32,
    /// How fast knockback grows with the meter: every hit's is multiplied by
    /// e to the power of this times the percent.
    #[reflect_attr(min = 0.0, speed = 0.0001)]
    pub knockback_growth: f32,
    /// The hardest any hit knocks the tank back, in metres per second.
    #[reflect_attr(min = 0.0, speed = 0.5)]
    pub knockback_cap: f32,
    /// Knockback at or above this, in metres per second, launches the tank
    /// into a tumble; below it, the tank is only shoved.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub launch_threshold: f32,
    /// A launch's upward speed as a share of its horizontal speed.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub launch_lift: f32,
    /// The fastest any hit throws the tank up, in metres per second, so it
    /// stays in view.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub launch_lift_cap: f32,
    /// Spin of a launch, in radians per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub launch_spin: f32,
    /// Share of a hit's knockback a tank already tumbling takes.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub juggle_share: f32,
    /// How fast a shove dies away, in metres per second squared.
    #[reflect_attr(min = 0.0, speed = 0.5)]
    pub knockback_decay: f32,
    /// Gravity multiplier while tumbling; above 1 lands sooner and heavier.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub tumble_gravity_scale: f32,
    /// How hard the movement keys steer a tumbling tank, in metres per
    /// second squared.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub tumble_steering: f32,
    /// Seconds on physics before the tank rights itself.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub recovery_time: f32,
    /// Seconds the tank takes to right itself.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub righting_time: f32,
    /// How high the tank hops while righting itself, in metres.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub righting_hop: f32,
    /// Seconds after righting in which a hit cannot launch the tank.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub immunity_time: f32,
    /// A tank below this height is knocked out, in metres.
    #[reflect_attr(speed = 0.1)]
    pub kill_height: f32,
    /// Seconds from a knockout to the respawn.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub respawn_delay: f32,
    /// Seconds after a respawn in which hits do nothing.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub respawn_invulnerability: f32,
    /// A tumbling tank faster than this, in metres per second, hits an
    /// upright tank it runs into.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub impact_min_speed: f32,
    /// Percent a tumbling tank adds to a tank it runs into, per metre per
    /// second of its speed.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub impact_damage_per_speed: f32,
    /// How close, in metres, a tumbling tank's centre must come to another's
    /// to hit it.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub impact_radius: f32,
    /// A tank slammed into a wall below this speed takes nothing, in metres
    /// per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub slam_min_speed: f32,
    /// Percent a slam adds, for each metre per second into the wall.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub slam_damage_per_speed: f32,
    /// The most percent one slam adds.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub slam_max_damage: f32,
    /// Share of its speed into a wall a tumbling tank bounces off with.
    #[reflect_attr(min = 0.0, max = 1.0, speed = 0.01)]
    pub slam_restitution: f32,
    /// Seconds a full block shield can be held up.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub block_time: f32,
    /// Percent of damage a full block shield takes before it breaks.
    #[reflect_attr(min = 0.0, speed = 0.5)]
    pub block_strength: f32,
    /// Seconds an empty block shield takes to be full again.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub block_regrow: f32,
    /// Seconds a broken block shield cannot be raised.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub block_broken_time: f32,
    /// How fast camera shake dies away, in metres per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub shake_decay: f32,

    #[serde(skip)]
    #[reflect_skip]
    pub(crate) state: MeterState,
    /// The shove a hit gave the upright tank, in metres per second.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) knockback: Vec3,
    /// Seconds since the last launch, for the HUD.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) since_launch: f32,
    /// The height the tank stood at when it went down, which the camera
    /// keeps while it tumbles.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) rest_height: f32,
    /// Seconds left of a hit-stop freeze.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) hitstop: f32,
    /// A launch waiting for the hit-stop to end: velocity and spin.
    #[serde(skip)]
    #[reflect_skip]
    pending_launch: Option<(Vec3, f32)>,
    /// Camera shake, in metres, on the camera of the player in this tank.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) shake: f32,
    #[serde(skip)]
    #[reflect_skip]
    shake_phase: f32,
    /// How often it has gone down.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) launches: u32,
    /// Whether this tumble's air boost is spent.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) boosted: bool,
    /// Seconds a wall still counts as touched since it last was.
    #[serde(skip)]
    #[reflect_skip]
    wall_contact: f32,
    /// Seconds since the tank last slammed into a wall, for the HUD.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) since_slam: f32,
    /// The pose righting started from and the upright pose it ends at.
    #[serde(skip)]
    #[reflect_skip]
    righting: Option<(Transform, Transform)>,
    /// Tanks and breakable props this tumble has already hit.
    #[serde(skip)]
    #[reflect_skip]
    impacted: Vec<GameObjectRef>,
    /// Where the tank started: where it respawns.
    #[serde(skip)]
    #[reflect_skip]
    home: Option<Transform>,
}

impl Default for ComponentKnockout {
    fn default() -> Self {
        Self {
            team: 0,
            start_percent: 0.0,
            knockback_growth: 0.0087,
            knockback_cap: 45.0,
            launch_threshold: 11.0,
            launch_lift: 0.4,
            launch_lift_cap: 16.0,
            launch_spin: 6.0,
            juggle_share: 0.5,
            knockback_decay: 22.0,
            tumble_gravity_scale: 1.6,
            tumble_steering: 9.0,
            recovery_time: 1.2,
            righting_time: 0.35,
            righting_hop: 0.9,
            immunity_time: 0.6,
            kill_height: -9.0,
            respawn_delay: 4.0,
            respawn_invulnerability: 2.0,
            impact_min_speed: 6.0,
            impact_damage_per_speed: 0.8,
            impact_radius: 2.6,
            slam_min_speed: 8.0,
            slam_damage_per_speed: 0.8,
            slam_max_damage: 24.0,
            slam_restitution: 0.6,
            block_time: 3.0,
            block_strength: 45.0,
            block_regrow: 8.0,
            block_broken_time: 5.0,
            shake_decay: 3.0,
            state: MeterState::default(),
            knockback: Vec3::zeros(),
            since_launch: f32::INFINITY,
            rest_height: 0.0,
            hitstop: 0.0,
            pending_launch: None,
            shake: 0.0,
            shake_phase: 0.0,
            launches: 0,
            boosted: false,
            wall_contact: 0.0,
            since_slam: f32::INFINITY,
            righting: None,
            impacted: Vec::new(),
            home: None,
        }
    }
}

impl ComponentKnockout {
    pub(crate) fn tuning(&self) -> MeterTuning {
        MeterTuning {
            recovery_time: self.recovery_time,
            righting_time: self.righting_time,
            immunity_time: self.immunity_time,
            respawn_delay: self.respawn_delay,
            respawn_invulnerability: self.respawn_invulnerability,
            block: self.block(),
        }
    }

    pub(crate) fn block(&self) -> logic::BlockTuning {
        logic::BlockTuning {
            time: self.block_time,
            strength: self.block_strength,
            regrow: self.block_regrow,
            broken: self.block_broken_time,
        }
    }

    pub(crate) fn state(&self) -> &MeterState {
        &self.state
    }
}

/// PROTOTYPE (#610). A volume that knocks out any tank whose hull centre
/// enters it, such as the water channel: a box of `half_extents` around
/// the object, along the world's axes.
#[component(uuid = "12592b36-9c9d-404e-bc3f-1a8ff9557c1e")]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Knockout Zone (prototype)")]
#[serde(default)]
pub struct ComponentKnockoutZone {
    pub half_extents: Vec3,
}

impl Default for ComponentKnockoutZone {
    fn default() -> Self {
        Self {
            half_extents: vec3(2.0, 2.0, 2.0),
        }
    }
}

/// Whether `position` is inside a knockout zone.
pub(crate) fn in_knockout_zone(scene: &Scene, position: Vec3) -> bool {
    scene.objects_with::<ComponentKnockoutZone>().any(|zone| {
        let center = scene.world_transform(zone).position;
        scene
            .read_component::<ComponentKnockoutZone, _, _>(zone, |zone| {
                let offset = position - center;
                offset.x.abs() <= zone.half_extents.x
                    && offset.y.abs() <= zone.half_extents.y
                    && offset.z.abs() <= zone.half_extents.z
            })
            .unwrap_or(false)
    })
}

/// PROTOTYPE (#610). How a dummy drives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, TypeUuid, Serialize, Deserialize, Reflect)]
#[uuid = "32e77f14-ca1a-4a34-a01f-c496bc48406d"]
pub enum DummyMode {
    /// Drives round in a loop.
    DriveLoop,
    /// Stays where it is.
    StayPut,
    /// Fights the player: chases it, keeps its distance, shoots, boots and
    /// boosts away from knockout edges.
    #[default]
    Bot,
}

/// PROTOTYPE (#610). A tank with this takes no player input: it drives
/// itself as `mode` says.
#[component(uuid = "3f683c07-7266-4d61-9f27-e701d8018c05", hooks(Update))]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Dummy Driver (prototype)")]
#[serde(default)]
pub struct ComponentDummyDriver {
    pub mode: DummyMode,
    /// Throttle while driving the loop, -1 to 1.
    #[reflect_attr(min = -1.0, max = 1.0, speed = 0.01)]
    pub throttle: f32,
    /// Steering while driving the loop, -1 to 1; with the throttle it sets
    /// how wide the loop is.
    #[reflect_attr(min = -1.0, max = 1.0, speed = 0.01)]
    pub steer: f32,
    /// The gun a bot likes best of those it always has.
    pub gun: Gun,
    /// How far a bot goes for a gun or a powerup, in metres.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub pickup_reach: f32,
    /// How far a bot sees and shoots, in metres.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub sight: f32,
    /// The bot boots an enemy within this distance, in metres.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub boot_range: f32,
    /// How far off its aim wanders, in metres.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub aim_error: f32,
    /// Share of the shots coming at it the bot tries to dodge.
    #[reflect_attr(min = 0.0, max = 1.0, speed = 0.01)]
    pub dodge_skill: f32,
    /// Share of its falls in which the bot thinks of its air boost.
    #[reflect_attr(min = 0.0, max = 1.0, speed = 0.01)]
    pub recover_skill: f32,
    /// About how long the bot waits after a boot, mine or gravity well
    /// before it uses another, in seconds, whatever their cooldowns.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub ability_pause: f32,
    /// Seconds the bot shoots for before it holds its fire.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub burst_time: f32,
    /// Seconds it holds its fire for between bursts.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub burst_pause: f32,

    /// The enemy it fights, picked every frame.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) target: Option<GameObjectRef>,
    /// Seconds it has driven, which moves its aim and its patrol on.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) clock: f32,
    /// Seconds left of backing out of a spot it is stuck in.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) backing: f32,
    /// Seconds it has been trying to drive and not moving.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) stuck: f32,
    /// Seconds until it may use its next ability.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) ability_wait: Option<f32>,
    /// Where it drives next on its way, and the seconds until it looks for
    /// the way again.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) waypoint: Option<Vec3>,
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) repath: f32,
}

impl Default for ComponentDummyDriver {
    fn default() -> Self {
        Self {
            mode: DummyMode::Bot,
            throttle: 0.6,
            steer: 0.35,
            gun: Gun::Rifle,
            pickup_reach: 16.0,
            sight: 18.0,
            boot_range: 6.0,
            aim_error: 1.8,
            dodge_skill: 0.12,
            recover_skill: 0.6,
            ability_pause: 7.0,
            burst_time: 1.1,
            burst_pause: 1.2,
            target: None,
            clock: 0.0,
            backing: 0.0,
            stuck: 0.0,
            ability_wait: None,
            waypoint: None,
            repath: 0.0,
        }
    }
}

impl ComponentUpdate for ComponentDummyDriver {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let dt = resources.time.delta_time().max(0.0);
        let speed = scene
            .read_component::<crate::tank::ComponentTankController, _, _>(
                game_object,
                |controller| controller.speed.abs(),
            )
            .unwrap_or(0.0);
        let upright = scene
            .read_component::<ComponentKnockout, _, _>(game_object, |knockout| {
                knockout.state.is_upright()
            })
            .unwrap_or(false);
        // A share of its own, so no two bots act in step.
        let own = bot::roll(scene, game_object, 0);
        let Some(driver) = this.write(scene, |driver| {
            driver.clock += dt;
            driver.repath -= dt;
            // Its first ability comes at a time of its own.
            let wait = driver.ability_wait.unwrap_or(driver.ability_pause * own);
            driver.ability_wait = Some((wait - dt).max(0.0));
            driver.backing = (driver.backing - dt).max(0.0);
            driver.stuck = if upright && speed < 0.4 {
                driver.stuck + dt
            } else {
                0.0
            };
            if driver.stuck > 0.8 {
                driver.stuck = 0.0;
                driver.backing = 0.9;
            }
            *driver
        }) else {
            return;
        };
        if driver.mode != DummyMode::Bot {
            return;
        }
        let target =
            bot::pick_target(scene, game_object).map(|to| GameObjectRef::new(scene.uuid(to)));
        let _ = this.write(scene, |driver| driver.target = target);
        let distance = bot::target(scene, game_object).map_or(f32::INFINITY, |(_, far)| far);
        let _ = scene.write_component::<ComponentTankGuns, _>(game_object, |guns| {
            guns.choose(bot::choice(&driver, guns, distance));
        });
        if driver.repath <= 0.0 {
            let waypoint = bot::waypoint(scene, game_object, &driver);
            let _ = this.write(scene, |driver| {
                driver.waypoint = waypoint;
                driver.repath = 0.3 + 0.2 * own;
            });
        }
    }
}

/// Who drives a tank this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TankControl {
    /// The player's input, as for every tank outside the prototype.
    Player,
    /// Nobody: the tank is down, hooked, blocking, out or frozen by a hit. The camera
    /// follows `camera_focus`.
    Locked { camera_focus: Vec3 },
    /// The dummy driver, with this throttle and steering.
    Dummy { throttle: f32, steer: f32 },
    /// The bot, with this throttle and steering, or along `way` with quick
    /// driving, aiming at `aim` and shooting while `fire`.
    Bot {
        throttle: f32,
        steer: f32,
        way: Vec3,
        aim: Vec3,
        fire: bool,
    },
}

/// Who drives `tank` this frame: [`TankControl::Player`] for any tank
/// without the prototype's components.
pub fn tank_control(scene: &Scene, tank: GameObject) -> TankControl {
    let locked = scene
        .read_component::<ComponentKnockout, _, _>(tank, |knockout| {
            (!knockout.state.is_upright() || knockout.hitstop > 0.0).then_some(knockout.rest_height)
        })
        .flatten();
    // It holds still behind its shield.
    let blocking = scene
        .read_component::<ComponentKnockout, _, _>(tank, |knockout| knockout.state.is_blocking())
        .unwrap_or(false);
    if blocking {
        return TankControl::Locked {
            camera_focus: scene.world_transform(tank).position,
        };
    }
    let over = domination::winner(scene).is_some() && scene.has::<ComponentKnockout>(tank);
    if let Some(rest_height) = locked.or_else(|| over.then_some(0.0)) {
        // Everything holds still once a match is won, too.
        let mut camera_focus = scene.world_transform(tank).position;
        camera_focus.y = rest_height;
        return TankControl::Locked { camera_focus };
    }
    match scene.read_component::<ComponentDummyDriver, _, _>(tank, |driver| *driver) {
        Some(driver) => match driver.mode {
            DummyMode::DriveLoop => TankControl::Dummy {
                throttle: driver.throttle.clamp(-1.0, 1.0),
                steer: driver.steer.clamp(-1.0, 1.0),
            },
            DummyMode::StayPut => TankControl::Dummy {
                throttle: 0.0,
                steer: 0.0,
            },
            DummyMode::Bot => bot::control(scene, tank, &driver),
        },
        None => TankControl::Player,
    }
}

/// The team `tank` plays for, when it has one.
pub(crate) fn team_of(scene: &Scene, tank: GameObject) -> Option<u32> {
    scene
        .read_component::<ComponentKnockout, _, _>(tank, |knockout| knockout.team)
        .filter(|team| *team != 0)
}

/// Whether `a` and `b` fight each other: every two tanks but teammates.
pub(crate) fn are_enemies(scene: &Scene, a: GameObject, b: GameObject) -> bool {
    let team = team_of(scene, a);
    a != b && (team.is_none() || team != team_of(scene, b))
}

/// Every tank with a meter that fights `tank` and is not knocked out.
pub(crate) fn enemies_of(scene: &Scene, tank: GameObject) -> Vec<GameObject> {
    scene
        .objects_with::<ComponentKnockout>()
        .filter(|&other| {
            are_enemies(scene, tank, other)
                && scene
                    .read_component::<ComponentKnockout, _, _>(other, |knockout| {
                        !knockout.state.is_knocked_out()
                    })
                    .unwrap_or(false)
        })
        .collect()
}

/// The [`enemies_of`] `tank` that it sees now itself, through fog and brush.
pub(crate) fn seen_enemies_of(scene: &Scene, tank: GameObject) -> Vec<GameObject> {
    let vision = tank_vision(scene, tank);
    let mut enemies = enemies_of(scene, tank);
    enemies.retain(|&enemy| {
        vision.sees_unit(
            scene.uuid(enemy),
            ground(scene.world_transform(enemy).position),
        )
    });
    enemies
}

/// What a tank fired, threw or put down, as fog of war decides on it.
#[derive(Clone, Copy, Default)]
pub(crate) struct Owned {
    pub owner: Option<GameObject>,
    /// The tank that carries it, when one does.
    pub carrier: Option<GameObject>,
    /// What is left of its flight, for a round.
    pub flight: Option<Flight>,
}

/// Everything in `scene` that a tank fired, threw or put down, but the walls it
/// raised: those are cover.
pub(crate) fn owned_objects(scene: &Scene) -> impl Iterator<Item = GameObject> + '_ {
    scene
        .objects_with::<guns::ComponentGunRound>()
        .chain(scene.objects_with::<abilities::ComponentBumperMine>())
        .chain(scene.objects_with::<well::ComponentGravityWell>())
        .chain(scene.objects_with::<gadgets::ComponentGadgetShot>())
        .chain(scene.objects_with::<gadgets::ComponentStickyBomb>())
        .chain(scene.objects_with::<gadgets::ComponentBouncePad>())
}

/// Whose `object` is, when it is one of the [`owned_objects`].
pub(crate) fn owned(scene: &Scene, object: GameObject) -> Option<Owned> {
    let by = |owner: GameObjectRef| Owned {
        owner: owner.game_object(scene),
        ..Default::default()
    };
    scene
        .read_component::<guns::ComponentGunRound, _, _>(object, |round| Owned {
            flight: Some(Flight {
                direction: round.direction,
                radius: round.tuning.radius,
                reach: round.reach,
            }),
            ..by(round.owner)
        })
        .or_else(|| {
            scene.read_component::<gadgets::ComponentStickyBomb, _, _>(object, |bomb| Owned {
                carrier: bomb.carrier.and_then(|carrier| carrier.game_object(scene)),
                ..by(bomb.owner)
            })
        })
        .or_else(|| {
            scene.read_component::<abilities::ComponentBumperMine, _, _>(object, |m| by(m.owner))
        })
        .or_else(|| {
            scene.read_component::<well::ComponentGravityWell, _, _>(object, |w| by(w.owner))
        })
        .or_else(|| {
            scene.read_component::<gadgets::ComponentGadgetShot, _, _>(object, |s| by(s.owner))
        })
        .or_else(|| {
            scene.read_component::<gadgets::ComponentBouncePad, _, _>(object, |p| by(p.owner))
        })
}

/// Whether the player's input drives `tank`.
pub(crate) fn is_player(scene: &Scene, tank: GameObject) -> bool {
    !scene.has::<ComponentDummyDriver>(tank)
}

/// The middle of `tank`'s hull, however it lies.
pub(crate) fn hull_center(scene: &Scene, tank: GameObject) -> Vec3 {
    let pose = scene.world_transform(tank);
    pose.position + pose.rotation * Vec3::y() * HULL_CENTER_HEIGHT
}

/// Where shots hit `tank`. Early in a dodge that is still where it dodged
/// from: a shot it has just left behind would have hit it.
pub(crate) fn hit_center(scene: &Scene, tank: GameObject) -> Vec3 {
    let center = hull_center(scene, tank);
    scene
        .read_component::<abilities::ComponentTankAbilities, _, _>(tank, |abilities| {
            abilities
                .dodge_elapsed
                .is_some_and(|elapsed| elapsed <= abilities.dodge_perfect_window)
                .then_some(abilities.dodge_from)
        })
        .flatten()
        .unwrap_or(center)
}

/// What a round, beam or blast reaching `tank` now does.
pub(crate) fn evade(scene: &Scene, tank: GameObject) -> Evade {
    scene
        .read_component::<abilities::ComponentTankAbilities, _, _>(tank, |abilities| {
            logic::evade(
                abilities.dodge_elapsed,
                abilities.dodge_perfect_window,
                abilities.dodge_immunity,
            )
        })
        .unwrap_or(Evade::Hit)
}

/// `tank` dodged a shot at `point` perfectly: its gun is full again, and the
/// game slows down for a moment when it is the player's.
pub(crate) fn perfect_dodge(scene: &mut Scene, tank: GameObject, point: Vec3) {
    let _ = scene.write_component::<ComponentTankGuns, _>(tank, ComponentTankGuns::refill);
    let player = is_player(scene, tank);
    let _ = scene.write_component::<abilities::ComponentTankAbilities, _>(tank, |abilities| {
        abilities.since_perfect = 0.0;
        if player {
            abilities.slow_left = abilities.perfect_slow_time;
        }
    });
    let _ = scene.write_component::<ComponentKnockout, _>(tank, |knockout| {
        knockout.shake = knockout.shake.max(0.2);
    });
    let star = flash(scene, FlashKind::Perfect, point, point, 4.2, 0.45);
    let sparks = crate::combat_vfx::spawn_impact(scene, point, true);
    give_away(scene, tank, &[star, sparks]);
}

/// A shape [`hud::ComponentPoiseHud`] draws over the world for a moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, TypeUuid, Serialize, Deserialize, Reflect)]
#[uuid = "0f7a7f5a-6a7e-4e0a-9d57-0b8f0a2c4d61"]
pub enum FlashKind {
    /// A rail shot, from `from` to `to`.
    #[default]
    Beam,
    /// A ring opening round `from`.
    Blast,
    /// A perfect dodge's star at `from`.
    Perfect,
}

/// PROTOTYPE (#610). A shape shown for `duration` seconds.
#[component(uuid = "7d2f7c3e-1b57-4c84-8c0e-9a3f5b6e2d10", hooks(Update))]
#[derive(Clone, Copy, Default)]
#[reflect_attr(name = "Flash (prototype)")]
#[serde(default)]
pub struct ComponentFlash {
    pub kind: FlashKind,
    pub from: Vec3,
    pub to: Vec3,
    pub radius: f32,
    pub duration: f32,
    pub age: f32,
    /// The tank it gives away: brush that hides the tank hides it too.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) gives_away: Option<GameObjectRef>,
}

impl ComponentUpdate for ComponentFlash {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let dt = resources.time.delta_time().max(0.0);
        let over = this
            .write(scene, |flash| {
                flash.age += dt;
                flash.age >= flash.duration
            })
            .unwrap_or(false);
        if over {
            scene.delete(game_object);
        }
    }
}

pub(crate) fn flash(
    scene: &mut Scene,
    kind: FlashKind,
    from: Vec3,
    to: Vec3,
    radius: f32,
    duration: f32,
) -> GameObject {
    let object = scene.create(
        Some(ComponentID {
            name: "Flash".into(),
            ..Default::default()
        }),
        None,
    );
    scene.add_component(
        object,
        ComponentFlash {
            kind,
            from,
            to,
            radius,
            duration,
            age: 0.0,
            gives_away: None,
        },
    );
    object
}

/// Ties `effects`, the dust, sparks and flashes of what `tank` just did, to it,
/// so they do not show where brush hides it.
pub(crate) fn give_away(scene: &mut Scene, tank: GameObject, effects: &[GameObject]) {
    let tank = Some(GameObjectRef::new(scene.uuid(tank)));
    for &effect in effects {
        let _ = scene.write_component::<ComponentCombatEffectLifetime, _>(effect, |effect| {
            effect.gives_away = tank;
        });
        let _ = scene.write_component::<ComponentFlash, _>(effect, |flash| flash.gives_away = tank);
    }
    crate::vision::refresh(scene, effects);
}

/// Shakes the camera of the player in `tank` after it was placed this frame,
/// as hard as the tank's shake says. Nothing for any other tank.
pub fn shake_camera(scene: &mut Scene, tank: GameObject, camera: GameObjectRef) {
    let Some((shake, phase)) = scene
        .read_component::<ComponentKnockout, _, _>(tank, |knockout| {
            (knockout.shake, knockout.shake_phase)
        })
        .filter(|(shake, _)| *shake > 1e-3)
    else {
        return;
    };
    let Some(camera) = camera.game_object(scene) else {
        return;
    };
    let pose = scene.world_transform(camera);
    let offset = vec3(
        (phase * 53.0).sin() + (phase * 31.0).cos() * 0.5,
        0.0,
        (phase * 47.0).cos() + (phase * 29.0).sin() * 0.5,
    ) * shake;
    place(scene, camera, pose.position + offset, pose.rotation);
}

/// A hit on a tank's meter: what it adds and how hard it knocks back.
#[derive(Clone, Copy)]
pub(crate) struct Hit {
    /// Percent added to the meter.
    pub damage: f32,
    /// Knockback at 0%, in metres per second; the target's meter multiplies
    /// it.
    pub knockback: f32,
    /// Horizontal unit direction of the knockback.
    pub direction: Vec3,
    /// A launch's upward speed as a share of its horizontal speed, instead
    /// of the target's own.
    pub lift: Option<f32>,
    /// Whether it launches however low the knockback.
    pub launches: bool,
    /// Seconds the hit tank freezes for first.
    pub hitstop: f32,
    /// Camera shake on the hit tank, in metres.
    pub shake: f32,
    /// Whose hit it is, when it is somebody's.
    pub attack: Option<tally::Attack>,
    /// Whether it passes on the speed of an earlier hit, which the
    /// attacker's powerups went into already.
    pub passed_on: bool,
}

impl Default for Hit {
    fn default() -> Self {
        Self {
            damage: 0.0,
            knockback: 0.0,
            direction: Vec3::z(),
            lift: None,
            launches: false,
            hitstop: 0.0,
            shake: 0.0,
            attack: None,
            passed_on: false,
        }
    }
}

/// Deals `hit` to `target`: its meter goes up, and it is shoved, launched
/// into a tumble or pushed while tumbling, as hard as the meter says. Every
/// hit in the prototype comes through here, so all share one curve.
pub(crate) fn strike(scene: &mut Scene, target: GameObject, hit: Hit) -> Option<Reaction> {
    // Heavy hits are for enemies: a tank's own blast throws it as always, and
    // so does its sticky bomb a teammate who took it over.
    let attacker = hit
        .attack
        .filter(|_| !hit.passed_on)
        .and_then(|attack| attack.by.game_object(scene))
        .filter(|&by| are_enemies(scene, by, target));
    let boost = attacker.map_or(1.0, |by| powerups::knockback_share(scene, by));
    let (reaction, rise, spin, juggle, cap) =
        scene.write_component::<ComponentKnockout, _>(target, |knockout| {
            let speed = knockback_speed(
                hit.knockback * boost,
                knockout.state.percent + hit.damage.max(0.0),
                knockout.knockback_growth,
                knockout.knockback_cap,
            );
            let threshold = if hit.launches {
                0.0
            } else {
                knockout.launch_threshold
            };
            let reaction = knockout.state.hit(hit.damage, speed, threshold);
            if !matches!(reaction, Reaction::Ignored | Reaction::Blocked) {
                knockout.hitstop = knockout.hitstop.max(hit.hitstop);
                knockout.shake = knockout.shake.max(hit.shake);
            }
            if let Reaction::Shove(speed) = reaction {
                // A stream of small hits adds up, but never past a launch.
                let most = speed.max(knockout.launch_threshold);
                let shove = knockout.knockback + hit.direction * speed;
                knockout.knockback = shove.cap_magnitude(most);
            }
            (
                reaction,
                (speed * hit.lift.unwrap_or(knockout.launch_lift)).min(knockout.launch_lift_cap),
                knockout.launch_spin,
                knockout.juggle_share,
                knockout.knockback_cap,
            )
        })?;
    if let Some(attack) = hit.attack {
        tally::record_hit(scene, target, attack, hit.damage.max(0.0), reaction);
    }
    match reaction {
        Reaction::Launch(speed) => {
            let velocity = hit.direction * speed + Vec3::y() * rise;
            if hit.hitstop > 0.0 {
                let _ = scene.write_component::<ComponentKnockout, _>(target, |knockout| {
                    knockout.pending_launch = Some((velocity, spin));
                });
            } else {
                knock_down(scene, target, velocity, spin);
            }
        }
        Reaction::Juggle(speed) => {
            let velocity = body_velocity(scene, target);
            let push = (hit.direction * speed + Vec3::y() * rise) * juggle;
            let pushed = (velocity + push).cap_magnitude(cap);
            push_body(scene, target, pushed - velocity);
        }
        Reaction::Shove(_) | Reaction::Ignored | Reaction::Blocked => {}
    }
    Some(reaction)
}

/// `tank`, tumbling or hooked, runs into a wall at `speed` at `point`: its
/// meter goes up by the speed, with a burst and a shake. Touches that follow
/// each other closely are one contact and count once.
pub(crate) fn slam(scene: &mut Scene, tank: GameObject, speed: f32, point: Vec3) {
    let hurt = scene
        .write_component::<ComponentKnockout, _>(tank, |knockout| {
            let touching = knockout.wall_contact > 0.0;
            knockout.wall_contact = WALL_CONTACT_GAP;
            let damage = slam_damage(
                speed,
                knockout.slam_min_speed,
                knockout.slam_damage_per_speed,
                knockout.slam_max_damage,
            );
            if touching || damage <= 0.0 {
                return None;
            }
            knockout.state.percent += damage;
            knockout.since_slam = 0.0;
            Some(damage)
        })
        .flatten();
    if let Some(damage) = hurt {
        tally::record_slam(scene, tank, damage);
        // Everyone near feels it, the less the further away they are.
        let near: Vec<_> = scene.objects_with::<ComponentKnockout>().collect();
        for other in near {
            let distance = (hull_center(scene, other) - point).magnitude();
            let share = (1.0 - distance / SLAM_SHAKE_RANGE).max(0.0);
            let _ = scene.write_component::<ComponentKnockout, _>(other, |knockout| {
                knockout.shake = knockout.shake.max((speed * 0.03).min(0.6) * share);
            });
        }
        let blast = flash(scene, FlashKind::Blast, point, point, 2.2, 0.25);
        let sparks = crate::combat_vfx::spawn_impact(scene, point, true);
        let dust = crate::combat_vfx::spawn_impact(scene, point + Vec3::y() * 0.5, false);
        give_away(scene, tank, &[blast, sparks, dust]);
    }
}

/// Bounces the tumbling `tank` off a wall it is about to meet within `dt`
/// seconds, slamming it.
fn slam_tumbling(scene: &mut Scene, tank: GameObject, dt: f32) {
    let velocity = body_velocity(scene, tank);
    if velocity.magnitude() < 1.0 {
        return;
    }
    let obstacles = hull_obstacles(scene);
    let is_obstacle = |object| obstacles.contains(&object);
    let pose = scene.world_transform(tank);
    let ahead = dt.max(1.0 / 60.0) * 1.5;
    let first = TANK_COLLIDERS
        .into_iter()
        .filter_map(|(_, center, half_extents)| {
            scene.physics().cast_shape(
                ColliderShape::Cuboid { half_extents },
                pose.position + pose.rotation * center,
                pose.rotation,
                velocity,
                ahead,
                PhysicsQuery::in_groups(crate::collision::HULL).filtered(&is_obstacle),
            )
        })
        .min_by(|a, b| a.time_of_impact.total_cmp(&b.time_of_impact));
    let Some(hit) = first else {
        return;
    };
    let normal = hit.normal;
    let speed = -velocity.dot(&normal);
    let point = hull_center(scene, tank) + velocity * hit.time_of_impact - normal * 1.2;
    // Through a prop that breaks, a little slower. One contact lasts for several
    // frames, so a launch damages each prop once.
    let prop = breakable::prop_of(scene, hit.object).filter(|_| speed > 0.5);
    if let Some(prop) = prop.filter(|&prop| first_impact(scene, tank, prop)) {
        if let Some(velocity) = breakable::ram(scene, prop, velocity, speed, point) {
            ComponentRigidBody::set_linear_velocity(scene, tank, velocity);
            let _ = scene.write_component::<ComponentKnockout, _>(tank, |knockout| {
                knockout.shake = knockout.shake.max(0.25);
            });
            return;
        }
    }
    // Landing on top of cover is no slam into it.
    if speed <= 0.5 || normal.y.abs() > 0.6 {
        return;
    }
    let restitution = scene
        .read_component::<ComponentKnockout, _, _>(tank, |knockout| knockout.slam_restitution)
        .unwrap_or(0.0);
    ComponentRigidBody::set_linear_velocity(scene, tank, bounce(velocity, normal, restitution));
    slam(scene, tank, speed, point);
}

/// Whether the tumbling `tank` runs into `other` for the first time since it was
/// launched, which this remembers.
fn first_impact(scene: &mut Scene, tank: GameObject, other: GameObject) -> bool {
    let id = scene.uuid(other);
    scene
        .write_component::<ComponentKnockout, _>(tank, |knockout| {
            let first = knockout.impacted.iter().all(|hit| hit.id() != id);
            if first {
                knockout.impacted.push(GameObjectRef::new(id));
            }
            first
        })
        .unwrap_or(false)
}

/// Puts `tank` down: its rigid body turns dynamic and flies off at
/// `velocity`, tumbling at `spin` radians per second about the horizontal
/// axis square to it, so it rolls over the way it was hit.
pub(crate) fn knock_down(scene: &mut Scene, tank: GameObject, velocity: Vec3, spin: f32) {
    let position = scene.world_transform(tank).position;
    let Some(knockout) = scene.write_component::<ComponentKnockout, _>(tank, |knockout| {
        if knockout.state.is_upright() {
            knockout.rest_height = position.y;
        }
        knockout.state.knock_down();
        knockout.knockback = Vec3::zeros();
        knockout.since_launch = 0.0;
        knockout.launches += 1;
        knockout.righting = None;
        knockout.impacted.clear();
        knockout.boosted = false;
        knockout.pending_launch = None;
        knockout.clone()
    }) else {
        return;
    };
    set_body_type(scene, tank, RigidBodyType::Dynamic, &knockout);
    let flat = flatten_xz(velocity);
    let axis = if flat == Vec3::zeros() {
        Vec3::x()
    } else {
        Vec3::y().cross(&flat)
    };
    ComponentRigidBody::set_linear_velocity(scene, tank, velocity);
    // Mostly a roll over, with a little yaw so no two tumbles look alike.
    let tumble = axis * spin + Vec3::y() * spin * 0.35;
    ComponentRigidBody::set_angular_velocity(scene, tank, tumble);
}

/// Switches `tank`'s rigid body between kinematic control and dynamic
/// physics, from the next physics step on.
pub(crate) fn set_body_type(
    scene: &mut Scene,
    tank: GameObject,
    ty: RigidBodyType,
    knockout: &ComponentKnockout,
) {
    let dynamic = ty == RigidBodyType::Dynamic;
    let gravity_scale = if dynamic {
        knockout.tumble_gravity_scale
    } else {
        1.0
    };
    let _ = scene.write_component::<ComponentRigidBody, _>(tank, |body| {
        body.ty = ty;
        body.gravity_scale = gravity_scale;
    });
}

/// Whether physics moves `tank`: while it tumbles.
fn is_dynamic(scene: &Scene, tank: GameObject) -> bool {
    scene
        .read_component::<ComponentRigidBody, _, _>(tank, |body| body.ty == RigidBodyType::Dynamic)
        .unwrap_or(false)
}

/// The velocity of `tank`'s body: the physics' while it tumbles, zero while
/// kinematic.
pub(crate) fn body_velocity(scene: &Scene, tank: GameObject) -> Vec3 {
    if !is_dynamic(scene, tank) {
        return Vec3::zeros();
    }
    ComponentRigidBody::linear_velocity(scene, tank).unwrap_or_else(Vec3::zeros)
}

/// Adds `delta` to the velocity of `tank`'s body while it tumbles.
pub(crate) fn push_body(scene: &mut Scene, tank: GameObject, delta: Vec3) {
    if !is_dynamic(scene, tank) {
        return;
    }
    let mass = body_mass(scene, tank);
    ComponentRigidBody::apply_impulse(scene, tank, delta * mass);
}

/// The mass of `tank`'s body: its own and that of the boxes on and under it,
/// as the physics adds them up.
fn body_mass(scene: &Scene, tank: GameObject) -> f32 {
    let own = scene
        .read_component::<ComponentRigidBody, _, _>(tank, |body| body.mass)
        .unwrap_or(0.0);
    let boxes: f32 = scene
        .objects_with::<ComponentCollider>()
        .filter(|&object| object == tank || scene.is_descendant(tank, object))
        .filter_map(|object| {
            scene.read_component::<ComponentCollider, _, _>(object, |collider| {
                match collider.shape {
                    ColliderShape::Cuboid { half_extents } => {
                        collider.density * 8.0 * half_extents.product()
                    }
                    _ => 0.0,
                }
            })
        })
        .sum();
    own + boxes
}

/// Whether the straight line from `from` to `to` is clear of every static
/// obstacle a hull would stop at, such as walls and cover.
pub(crate) fn line_clear(scene: &Scene, from: Vec3, to: Vec3) -> bool {
    let along = to - from;
    let distance = along.magnitude();
    distance <= f32::EPSILON || wall_distance(scene, from, along / distance, distance).is_none()
}

/// How far from `from` along the unit `direction`, within `max` metres, the
/// first static obstacle a hull would stop at is.
pub(crate) fn wall_distance(scene: &Scene, from: Vec3, direction: Vec3, max: f32) -> Option<f32> {
    let obstacles = hull_obstacles(scene);
    let is_obstacle = |object| obstacles.contains(&object);
    scene
        .physics()
        .cast_ray(
            from,
            direction,
            max,
            true,
            PhysicsQuery::in_groups(crate::collision::HULL).filtered(&is_obstacle),
        )
        .map(|hit| hit.distance)
}

/// Places `object` at `position` and `rotation` in the world, keeping its
/// local scale.
pub(crate) fn place(
    scene: &mut Scene,
    object: GameObject,
    position: Vec3,
    rotation: UnitQuaternion<f32>,
) {
    let scale = scene.transform(object).scale;
    let world_scale = scene.world_transform(object).scale;
    scene.set_world_transform(
        object,
        Transform::from_components(position, rotation, world_scale).matrix(),
    );
    let _ = scene.write_component::<ComponentTransform, _>(object, |component| {
        component.transform.scale = scale;
    });
}

/// The height of the drive surface under `position`, if there is one within
/// a few metres.
pub(crate) fn ground_height(scene: &Scene, position: Vec3) -> Option<f32> {
    let surfaces = crate::drive_surface::drive_surfaces(scene);
    crate::drive_surface::surface_height_below(scene, &surfaces, position + Vec3::y() * 3.0, 8.0)
}

/// Whether the scene has any ground to fall off: a scene without drive
/// surfaces, such as a test's, never drops its tanks.
pub(crate) fn has_ground(scene: &Scene) -> bool {
    !crate::drive_surface::drive_surfaces(scene).is_empty()
}

/// The upright pose a tank lying at `pose` rights itself to: on the ground
/// under it, facing the way its nose points, or its belly when the nose
/// points straight up or down.
fn upright_pose(scene: &Scene, pose: &Transform, rest_height: f32) -> (Vec3, UnitQuaternion<f32>) {
    let mut heading = flatten_xz(pose.rotation * Vec3::z());
    if heading == Vec3::zeros() {
        heading = flatten_xz(pose.rotation * -Vec3::y());
    }
    let yaw = if heading == Vec3::zeros() {
        rotation_yaw(&pose.rotation)
    } else {
        heading.x.atan2(heading.z)
    };
    let mut position = pose.position;
    position.y = ground_height(scene, position).unwrap_or(rest_height);
    (position, UnitQuaternion::from_euler_angles(0.0, yaw, 0.0))
}

/// How far out a recovering tank is searched for a free spot, in metres,
/// and in what steps.
const FREE_SPOT_REACH: f32 = 8.0;
const FREE_SPOT_STEP: f32 = 0.25;
/// Extra clearance a recovering tank keeps from walls, in metres.
const FREE_SPOT_MARGIN: f32 = 0.05;

/// Whether an upright tank at `position` facing `rotation` overlaps no wall
/// or other blocking geometry: neither the box its hull drives with nor the
/// box it tumbles with.
pub(crate) fn hull_free(scene: &Scene, position: Vec3, rotation: UnitQuaternion<f32>) -> bool {
    let obstacles = hull_obstacles(scene);
    let is_obstacle = |object| obstacles.contains(&object);
    let margin = Vec3::repeat(FREE_SPOT_MARGIN);
    let boxes = [
        (
            crate::hull::TANK_COLLIDER_OFFSET,
            crate::hull::TANK_COLLIDER_HALF_EXTENTS,
        ),
        (TANK_COLLIDERS[0].1, TANK_COLLIDERS[0].2),
    ];
    boxes.iter().all(|&(offset, half_extents)| {
        scene
            .physics()
            .intersect_shape(
                ColliderShape::Cuboid {
                    half_extents: half_extents + margin,
                },
                position + rotation * offset,
                rotation,
                PhysicsQuery::in_groups(crate::collision::HULL).filtered(&is_obstacle),
            )
            .is_none()
    })
}

/// Where a tank lying at `pose` recovers to: upright on the ground under
/// it, or, when that would leave its hull inside a wall or other cover,
/// upright at the nearest free spot. It is never moved off the ground or
/// into a knockout zone, and on equal terms it moves towards `toward`, the
/// arena's playable side.
pub(crate) fn recovery_pose(
    scene: &Scene,
    pose: &Transform,
    rest_height: f32,
    toward: Vec3,
) -> (Vec3, UnitQuaternion<f32>) {
    let (position, rotation) = upright_pose(scene, pose, rest_height);
    let grounded = has_ground(scene);
    let height_at = |spot: Vec3| {
        if grounded {
            ground_height(scene, spot)
        } else {
            Some(rest_height)
        }
    };
    let free = |spot: Vec3| {
        let Some(height) = height_at(spot) else {
            return false;
        };
        let spot = vec3(spot.x, height, spot.z);
        hull_free(scene, spot, rotation) && !in_knockout_zone(scene, spot + Vec3::y() * 0.6)
    };
    // Right where it is when that is free, even at the edge of the ground.
    if hull_free(scene, position, rotation) {
        return (position, rotation);
    }
    match logic::nearest_free_spot(position, toward, FREE_SPOT_STEP, FREE_SPOT_REACH, free) {
        Some(spot) => {
            let height = height_at(spot).unwrap_or(position.y);
            (vec3(spot.x, height, spot.z), rotation)
        }
        None => (position, rotation),
    }
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Shows or hides `tank`'s model.
fn show_model(scene: &mut Scene, tank: GameObject, visible: bool) {
    let model = scene
        .children(tank)
        .find(|&child| scene.name(child) == MODEL_NAME);
    if let Some(model) = model {
        let _ = scene.write_component::<ComponentID, _>(model, |id| {
            if id.visible != visible {
                id.visible = visible;
            }
        });
    }
}

/// Takes `tank` out: it stops, hides and waits for its respawn.
fn knock_out(scene: &mut Scene, tank: GameObject, knockout: &mut ComponentKnockout) {
    let position = scene.world_transform(tank).position;
    knockout.state.knock_out();
    knockout.knockback = Vec3::zeros();
    knockout.righting = None;
    knockout.pending_launch = None;
    knockout.hitstop = 0.0;
    knockout.shake = knockout.shake.max(0.4);
    set_body_type(scene, tank, RigidBodyType::KinematicPositionBased, knockout);
    show_model(scene, tank, false);
    tally::record_knockout(scene, tank);
    // Picked-up guns and powerups go with it.
    let _ = scene.write_component::<ComponentTankGuns, _>(tank, ComponentTankGuns::reset);
    powerups::clear(scene, tank);
    let splash = vec3(position.x, position.y.max(knockout.kill_height), position.z);
    for offset in [Vec3::zeros(), vec3(0.6, 0.4, 0.0), vec3(-0.5, 0.2, 0.5)] {
        crate::combat_vfx::spawn_impact(scene, splash + offset, true);
    }
}

/// Whether the tumbling `tank` lies on something it can right itself from:
/// near the ground, or come to rest on top of cover.
fn grounded(scene: &Scene, tank: GameObject) -> bool {
    if !has_ground(scene) {
        return true;
    }
    let center = hull_center(scene, tank);
    ground_height(scene, center).is_some_and(|height| {
        center.y < height + GROUNDED_HEIGHT
            || body_velocity(scene, tank).magnitude() < 1.0 && center.y < height + 4.0
    })
}

impl ComponentUpdate for ComponentKnockout {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        input: &Input,
    ) {
        if crate::game_state::combat_paused(scene) {
            return;
        }
        let dt = resources.time.delta_time().max(0.0);
        let Some(mut knockout) = this.read(scene, Clone::clone) else {
            return;
        };
        let pose = scene.world_transform(game_object);
        if knockout.home.is_none() {
            knockout.state.percent = knockout.start_percent;
            let groups = crate::collision::team_groups(knockout.team);
            let colliders: Vec<_> = scene
                .descendants_with::<ComponentCollider>(game_object)
                .collect();
            for collider in colliders {
                let _ = scene.write_component::<ComponentCollider, _>(collider, |collider| {
                    collider.groups = groups;
                });
            }
        }
        let home = *knockout.home.get_or_insert(pose);
        knockout.since_launch += dt;
        knockout.since_slam += dt;
        knockout.wall_contact = (knockout.wall_contact - dt).max(0.0);
        knockout.shake = (knockout.shake - knockout.shake_decay.max(0.0) * dt).max(0.0);
        knockout.shake_phase += dt;

        // A hit-stop freezes the tank, and its launch waits for it to end.
        if knockout.hitstop > 0.0 {
            knockout.hitstop -= dt;
            if knockout.hitstop <= 0.0 {
                knockout.hitstop = 0.0;
                if let Some((velocity, spin)) = knockout.pending_launch.take() {
                    let _ = this.write(scene, |component| *component = knockout);
                    knock_down(scene, game_object, velocity, spin);
                    return;
                }
            }
            let _ = this.write(scene, |component| *component = knockout);
            return;
        }

        let tuning = knockout.tuning();
        let transition = knockout
            .state
            .tick(dt, &tuning, grounded(scene, game_object));
        if transition == Some(Transition::Respawn) {
            // Back at the start, at 0%, blinking while invulnerable.
            place(scene, game_object, home.position, home.rotation);
            knockout.state.percent = knockout.start_percent;
            knockout.rest_height = home.position.y;
            knockout.knockback = Vec3::zeros();
            show_model(scene, game_object, true);
            let _ = this.write(scene, |component| *component = knockout);
            return;
        }

        // Out of the arena: past the kill height, into a knockout zone or
        // far out of the map.
        if !knockout.state.is_knocked_out() {
            let centre = pose.position + Vec3::y() * 0.6;
            let out = pose.position.y < knockout.kill_height
                || pose.position.x.abs() > LOST_BEYOND
                || pose.position.z.abs() > LOST_BEYOND
                || in_knockout_zone(scene, centre);
            if out {
                knock_out(scene, game_object, &mut knockout);
                let _ = this.write(scene, |component| *component = knockout);
                return;
            }
        }

        match knockout.state.stance {
            Stance::Upright => {
                if transition == Some(Transition::Recovered) {
                    if let Some((_, upright)) = knockout.righting.take() {
                        place(scene, game_object, upright.position, upright.rotation);
                    }
                }
                // Driven off the ground, it falls.
                if has_ground(scene) && ground_height(scene, pose.position).is_none() {
                    let speed = scene
                        .read_component::<crate::tank::ComponentTankController, _, _>(
                            game_object,
                            |controller| controller.speed,
                        )
                        .unwrap_or(0.0);
                    let forward = flatten_xz(pose.rotation * Vec3::z());
                    let velocity = forward * speed + knockout.knockback;
                    let _ = this.write(scene, |component| *component = knockout.clone());
                    knock_down(scene, game_object, velocity, 1.5);
                    return;
                }
                let decay = knockout.knockback_decay;
                apply_knockback(scene, game_object, &mut knockout, dt, decay);
                // An invulnerable tank blinks.
                let blink = knockout.state.is_invulnerable()
                    && (knockout.state.invulnerable * BLINK_RATE).fract() < 0.5;
                show_model(scene, game_object, !blink);
            }
            Stance::KnockedDown { .. } => {
                // The player, or the bot, steers a tumbling tank a little.
                let steer = if is_player(scene, game_object) {
                    vec3(input.axis("move_right"), 0.0, input.axis("move_forward"))
                } else {
                    bot::way_back(scene, game_object)
                };
                if steer.magnitude_squared() > 1e-4 {
                    let steer = steer.normalize() * knockout.tumble_steering.max(0.0) * dt;
                    push_body(scene, game_object, steer);
                }
                knockout.impacted = impact_tanks(scene, game_object, &knockout);
                let _ = this.write(scene, |component| *component = knockout);
                slam_tumbling(scene, game_object, dt);
                return;
            }
            Stance::Righting { .. } => {
                if transition == Some(Transition::StartRighting) || knockout.righting.is_none() {
                    set_body_type(
                        scene,
                        game_object,
                        RigidBodyType::KinematicPositionBased,
                        &knockout,
                    );
                    // Clear of any wall it came to rest against or on.
                    let toward = home.position;
                    let (position, rotation) =
                        recovery_pose(scene, &pose, knockout.rest_height, toward);
                    let upright = Transform::from_components(position, rotation, pose.scale);
                    knockout.righting = Some((pose, upright));
                }
                if let Some((from, to)) = knockout.righting {
                    let t = smoothstep(knockout.state.righting_progress(&tuning));
                    let hop = (t * std::f32::consts::PI).sin() * knockout.righting_hop;
                    let position = from.position.lerp(&to.position, t) + Vec3::y() * hop;
                    let rotation = from.rotation.slerp(&to.rotation, t);
                    place(scene, game_object, position, rotation);
                }
            }
            Stance::Hooked | Stance::KnockedOut { .. } => {}
        }
        let _ = this.write(scene, |component| *component = knockout);
    }
}

/// Resets the prototype round in place: every tank with a meter back at its
/// spawn, upright, kinematic and at 0% with no knockouts, its abilities and
/// the bot's timers cleared, its starting guns full, every mine, well,
/// gadget and round in flight gone, every pickup and broken prop back, and the match at 0 : 0. Nothing
/// happens in a scene without the prototype's tanks.
pub fn reset_round(scene: &mut Scene) {
    let tanks: Vec<_> = scene.objects_with::<ComponentKnockout>().collect();
    if tanks.is_empty() {
        return;
    }
    let leftovers: Vec<_> = scene
        .objects_with::<abilities::ComponentBumperMine>()
        .chain(scene.objects_with::<well::ComponentGravityWell>())
        .chain(scene.objects_with::<guns::ComponentGunRound>())
        .chain(scene.objects_with::<ComponentFlash>())
        .collect();
    for object in leftovers {
        scene.delete(object);
    }
    gadgets::clear(scene);
    breakable::reset(scene);
    domination::reset(scene);
    pickups::reset(scene);
    for tank in tanks {
        tally::reset(scene, tank);
        reset_tank(scene, tank);
    }
}

/// Puts `tank` back at its start at once, as after a knockout: at its starting
/// percent and invulnerable for a moment, with full guns and no cooldowns. It
/// counts no knockout. For play-testing.
pub(crate) fn respawn_now(scene: &mut Scene, tank: GameObject) {
    let knockouts = scene
        .read_component::<ComponentKnockout, _, _>(tank, |knockout| knockout.state.knockouts)
        .unwrap_or(0);
    abilities::let_go(scene, tank);
    reset_tank(scene, tank);
    let _ = scene.write_component::<ComponentKnockout, _>(tank, |knockout| {
        knockout.state.knockouts = knockouts;
        knockout.state.invulnerable = knockout.respawn_invulnerability.max(0.0);
    });
}

/// Puts `tank` back at its start as new.
fn reset_tank(scene: &mut Scene, tank: GameObject) {
    let _ = scene.write_component::<ComponentTankGuns, _>(tank, ComponentTankGuns::reset);
    powerups::clear(scene, tank);
    let Some(knockout) = scene.write_component::<ComponentKnockout, _>(tank, |knockout| {
        // Keep the tuning and the spawn; drop every runtime state.
        *knockout = reset_runtime(knockout.clone());
        knockout.clone()
    }) else {
        return;
    };
    set_body_type(
        scene,
        tank,
        RigidBodyType::KinematicPositionBased,
        &knockout,
    );
    show_model(scene, tank, true);
    if let Some(home) = knockout.home {
        place(scene, tank, home.position, home.rotation);
    }
    let _ = scene.write_component::<abilities::ComponentTankAbilities, _>(tank, |abilities| {
        *abilities = abilities.reset();
    });
    let _ = scene.write_component::<gadgets::ComponentTankGadgets, _>(tank, |gadgets| {
        *gadgets = gadgets.reset();
    });
    let _ = scene.write_component::<ComponentDummyDriver, _>(tank, |driver| {
        driver.clock = 0.0;
        driver.backing = 0.0;
        driver.stuck = 0.0;
        driver.ability_wait = None;
        driver.waypoint = None;
        driver.repath = 0.0;
    });
    let _ = scene.write_component::<crate::tank::ComponentTankController, _>(tank, |controller| {
        controller.ammo = controller.max_ammo;
        controller.fire_cooldown_remaining = 0.0;
        controller.reload_remaining = 0.0;
    });
    drive::stop(scene, tank);
}

/// `knockout` with its tuning and home, and every runtime state as new.
fn reset_runtime(knockout: ComponentKnockout) -> ComponentKnockout {
    let fresh = ComponentKnockout::default();
    ComponentKnockout {
        state: MeterState {
            percent: knockout.start_percent,
            ..fresh.state
        },
        knockback: fresh.knockback,
        since_launch: fresh.since_launch,
        rest_height: knockout.home.map_or(0.0, |home| home.position.y),
        hitstop: fresh.hitstop,
        pending_launch: fresh.pending_launch,
        shake: fresh.shake,
        shake_phase: fresh.shake_phase,
        launches: fresh.launches,
        boosted: fresh.boosted,
        wall_contact: fresh.wall_contact,
        since_slam: fresh.since_slam,
        righting: fresh.righting,
        impacted: fresh.impacted,
        ..knockout
    }
}

/// Moves the upright `tank` by the shove it was given, stopping at walls,
/// and lets the shove die away at `decay`.
fn apply_knockback(
    scene: &mut Scene,
    tank: GameObject,
    knockout: &mut ComponentKnockout,
    dt: f32,
    decay: f32,
) {
    let speed = knockout.knockback.magnitude();
    if speed <= 1e-3 {
        knockout.knockback = Vec3::zeros();
        return;
    }
    let mut transform = scene.world_transform(tank);
    transform.rotation = level_rotation(&transform.rotation);
    let (movement, contact) = sweep_hull(scene, &transform, knockout.knockback * dt);
    if movement != Vec3::zeros() {
        let pose = scene.world_transform(tank);
        place(scene, tank, pose.position + movement, pose.rotation);
    }
    if let Some(normal) = contact {
        // A wall takes the part of the shove pushing into it.
        let into = knockout.knockback.dot(&normal);
        if into < 0.0 {
            knockout.knockback -= normal * into;
        }
    }
    let slowed = (speed - decay.max(0.0) * dt).max(0.0);
    knockout.knockback *= slowed / speed;
}

/// Hits each upright tank the tumbling `tank` runs into fast enough, once
/// per tumble. Returns the tanks it has hit so far.
fn impact_tanks(
    scene: &mut Scene,
    tank: GameObject,
    knockout: &ComponentKnockout,
) -> Vec<GameObjectRef> {
    let mut impacted = knockout.impacted.clone();
    let velocity = body_velocity(scene, tank);
    let speed = velocity.magnitude();
    if speed < knockout.impact_min_speed {
        return impacted;
    }
    let position = scene.world_transform(tank).position;
    let others: Vec<_> = scene
        .objects_with::<ComponentKnockout>()
        .filter(|&other| are_enemies(scene, tank, other))
        .collect();
    for other in others {
        let id = scene.uuid(other);
        if impacted.iter().any(|hit| hit.id() == id) {
            continue;
        }
        let offset = scene.world_transform(other).position - position;
        if offset.magnitude() > knockout.impact_radius {
            continue;
        }
        let mut direction = flatten_xz(velocity);
        if direction == Vec3::zeros() {
            direction = flatten_xz(offset);
        }
        strike(
            scene,
            other,
            Hit {
                damage: speed * knockout.impact_damage_per_speed,
                // Its own meter already made it this fast.
                knockback: speed * 0.35,
                direction,
                shake: 0.25,
                // The hit that threw it is behind this one too.
                attack: tally::last_attack(scene, tank),
                passed_on: true,
                ..Default::default()
            },
        );
        let between = position + offset * 0.5 + vec3(0.0, 0.8, 0.0);
        let sparks = crate::combat_vfx::spawn_impact(scene, between, true);
        give_away(scene, tank, &[sparks]);
        impacted.push(GameObjectRef::new(id));
    }
    impacted
}

/// The collider shapes the prototype tank prefab carries, for the generator
/// and for checks: (name, centre in the tank's frame, half extents).
pub const TANK_COLLIDERS: [(&str, Vec3, Vec3); 2] = [
    (
        "Hull Collider",
        Vec3::new(0.0, 0.66, -0.2),
        Vec3::new(1.1, 0.52, 1.35),
    ),
    (
        "Turret Collider",
        Vec3::new(0.0, 1.5, 0.05),
        Vec3::new(0.62, 0.32, 0.72),
    ),
];

/// A collider component for one of [`TANK_COLLIDERS`].
pub fn tank_collider(half_extents: Vec3) -> ComponentCollider {
    ComponentCollider {
        shape: ColliderShape::Cuboid { half_extents },
        friction: 0.7,
        density: 60.0,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests;
