//! PROTOTYPE (#610): the tanks' abilities. A spring boot fired at the
//! cursor, a grappling hook swung by the turret, a dodge that is a recovery
//! boost in the air, an anchor against knockback, bumper mines and the
//! gravity well.

use super::loadout::{self, Ability, CHANGE_ACTIONS, SLOT_ACTIONS};
use super::logic::{boot_hit, hook_lets_go, Stance, Swing, SwingTuning};
use super::tally::{Attack, Cause};
use super::well::ComponentGravityWell;
use super::{
    body_velocity, bot, drive, enemies_of, flash, knock_down, line_clear, place, slam, strike,
    wall_distance, ComponentDummyDriver, ComponentKnockout, FlashKind, Hit,
};
use crate::hull::{level_rotation, sweep_hull};
use crate::tank::ComponentTankController;
use crate::vision::flatten_xz;
use calyx_engine::assets::AssetRef;
use calyx_engine::component::{
    component, ComponentEventContext, ComponentID, ComponentMesh, ComponentRigidBody,
    ComponentUpdate, HookTarget,
};
use calyx_engine::input::Input;
use calyx_engine::math::Transform;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, GameObjectRef, Scene};
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec3, Vec3};

/// The input action that dodges, and air-boosts out of a tumble.
pub const BOOST_ACTION: &str = "boost";
/// The input action that resets the prototype round.
pub const RESET_ACTION: &str = "reset";
/// The input action that respawns the player at once, for play-testing.
pub const RESPAWN_ACTION: &str = "respawn_now";
/// The input action that leaves a finished match.
pub const LEAVE_ACTION: &str = "leave_match";

/// How high above a tank's origin the hook line attaches, in metres.
const HOOK_HEIGHT: f32 = 1.0;
/// How fast a hooked tank is lifted to its swing, in metres per second.
const HOOK_LIFT_SPEED: f32 = 6.0;
/// The spin of a tank dropped off the hook, in radians per second.
const DROP_SPIN: f32 = 4.0;
/// How close the flying hook must come to its target to latch, in metres.
const LATCH_DISTANCE: f32 = 0.8;
/// How high above the ground the boot's spring flies, in metres.
const BOOT_HEIGHT: f32 = 0.8;
/// How far in front of the tank's centre the spring is anchored, in metres.
const BOOT_ANCHOR: f32 = 1.2;
/// How long the boot holds at the end of its kick before springing back,
/// in seconds, so the kick reads.
const BOOT_HOLD: f32 = 0.12;
/// The radius a kick finds a tank within, around its centre, in metres.
const BOOT_TARGET_RADIUS: f32 = 1.2;
/// `game/meshes/arena_cube`, a unit cube.
const CUBE_MESH: &str = "4d2d87eb-60b4-4dcc-b3d4-67bc444396c9";
/// Sunny Battlefield's `hazard_yellow`, `hazard_black` and `metal`.
pub(super) const YELLOW_MATERIAL: &str = "d7c59bc7-72c8-5803-b4d2-f957fedbd2a6";
pub(super) const BLACK_MATERIAL: &str = "38294ccb-6ce1-55d1-a7cd-758e8daccc2f";
pub(super) const METAL_MATERIAL: &str = "b5d9e6ac-69d2-5093-8e43-58e4d0a1c6c2";

/// What the hook is doing.
#[derive(Clone, Copy, Default)]
pub(crate) enum Hook {
    #[default]
    Idle,
    /// Flying out towards `target`, or towards `aim` when it has none.
    Flying {
        target: Option<GameObjectRef>,
        head: Vec3,
        aim: Vec3,
    },
    /// Latched on and swinging `target` round, for `elapsed` seconds, the
    /// last `blocked` of them with cover across the line.
    Latched {
        target: GameObjectRef,
        swing: Swing,
        elapsed: f32,
        blocked: f32,
    },
    /// Coming back empty.
    Retracting { head: Vec3 },
}

/// What the spring boot is doing.
#[derive(Clone, Copy, Default)]
pub(crate) enum Boot {
    #[default]
    Idle,
    /// Compressing the spring before it fires, `elapsed` seconds in.
    WindingUp { elapsed: f32 },
    /// Springing out along `direction`, `extent` metres from the tank.
    Extending { direction: Vec3, extent: f32 },
    /// Springing back from `extent` metres out, once it has held there for
    /// `hold` more seconds.
    Retracting {
        direction: Vec3,
        extent: f32,
        hold: f32,
    },
}

/// How the HUD draws the boot this frame.
pub(crate) struct BootView {
    pub origin: Vec3,
    pub head: Vec3,
    pub direction: Vec3,
    /// How far through its wind-up the spring is, 0 to 1, while it winds up.
    pub winding: Option<f32>,
}

/// PROTOTYPE (#610). A tank's abilities, with their tuning.
#[component(uuid = "5f74cef2-5b9d-46bd-922a-3b5a6f111a30", hooks(Update))]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Abilities (prototype)")]
#[serde(default)]
pub struct ComponentTankAbilities {
    /// Seconds the spring compresses before the boot fires.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub boot_windup: f32,
    /// How far the boot springs out from the front of the tank, in metres.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub boot_range: f32,
    /// How fast the boot springs out, in metres per second.
    #[reflect_attr(min = 0.1, speed = 0.5)]
    pub boot_extend_speed: f32,
    /// How fast the boot springs back, in metres per second.
    #[reflect_attr(min = 0.1, speed = 0.5)]
    pub boot_retract_speed: f32,
    /// Radius of the boot's kicking end, in metres.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub boot_radius: f32,
    /// Percent a kick adds to the meter.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub boot_damage: f32,
    /// A kick's knockback at 0%, in metres per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub boot_knockback: f32,
    /// Seconds both tanks freeze for when a kick lands.
    #[reflect_attr(min = 0.0, speed = 0.005)]
    pub boot_hitstop: f32,
    /// Camera shake when a kick lands, in metres.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub boot_shake: f32,
    /// Seconds between boots, counted from the press.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub boot_cooldown: f32,
    /// How far the hook reaches, in metres.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub hook_range: f32,
    /// How near the aim point a tank must be for the hook to go for it, in
    /// metres.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub hook_aim_assist: f32,
    /// How fast the hook flies, in metres per second.
    #[reflect_attr(min = 0.1, speed = 0.5)]
    pub hook_speed: f32,
    /// Seconds before hooking again after a throw or a broken hook.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub hook_cooldown: f32,
    /// Seconds before hooking again after a miss.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub hook_miss_cooldown: f32,
    /// Seconds cover must stand across the line to break it.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub hook_break_time: f32,
    /// Share of its speed into a wall a hooked tank bounces off with.
    #[reflect_attr(min = 0.0, max = 1.0, speed = 0.01)]
    pub hook_bounce: f32,
    /// The longest a swing lasts, in seconds, before the line snaps and the
    /// hooked tank flies off as if released.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub hook_time_limit: f32,
    /// The radius a hooked tank swings at, in metres: the hook reels it in,
    /// or pays out when a wall pressed it closer.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub swing_radius: f32,
    /// How fast the hook reels a tank in or out to the swing radius, in
    /// metres per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub reel_speed: f32,
    /// How hard the swing pulls the hooked tank towards where the turret
    /// points, in radians per second squared per radian it trails behind.
    #[reflect_attr(min = 0.0, speed = 0.5)]
    pub swing_stiffness: f32,
    /// How much the swing's own speed is damped, per second; lower whips
    /// past the turret, higher settles on it.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub swing_damping: f32,
    /// The swing's top angular acceleration, in radians per second squared.
    #[reflect_attr(min = 0.0, speed = 0.5)]
    pub swing_max_acceleration: f32,
    /// The swing's top speed, in radians per second.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub swing_max_speed: f32,
    /// How high a hooked tank is lifted while it swings, in metres.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub swing_height: f32,
    /// A throw's knockback at 0%, as a share of the swing's speed at
    /// release.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub throw_strength: f32,
    /// Upward speed of a throw, as a share of its speed along the ground.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub throw_lift: f32,
    /// Percent a throw adds to the meter.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub throw_damage: f32,
    /// The dodge's speed, in metres per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub dodge_speed: f32,
    /// Seconds the dash lasts.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub dodge_time: f32,
    /// Seconds from its start in which a shot that would have hit the tank
    /// goes back at its shooter and fills the tank's gun.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub dodge_perfect_window: f32,
    /// How long a perfect dodge by the player slows the game down, in real
    /// seconds.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub perfect_slow_time: f32,
    /// How fast the game runs while it is slowed down, 1 for full speed.
    #[reflect_attr(min = 0.05, max = 1.0, speed = 0.01)]
    pub perfect_slow_scale: f32,
    /// Seconds from its start in which shots do nothing to the tank.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub dodge_immunity: f32,
    /// Seconds a dodge takes to come back.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub dodge_cooldown: f32,
    /// The air boost's speed, in metres per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub boost_speed: f32,
    /// The air boost's upward speed, in metres per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub boost_lift: f32,
    /// Share of its velocity a boosting tank keeps.
    #[reflect_attr(min = 0.0, max = 1.0, speed = 0.01)]
    pub boost_carry: f32,
    /// Seconds between air boosts; one per tumble at most.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub boost_cooldown: f32,
    /// The abilities on the three slots.
    pub first: Ability,
    pub second: Ability,
    pub third: Ability,
    /// The most bumper mines a tank keeps out; another replaces the oldest.
    #[reflect_attr(min = 1.0, speed = 0.05)]
    pub mine_count: u32,
    /// Seconds before a mine can go off.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub mine_arm_time: f32,
    /// How close a tank must come to a mine to set it off, in metres.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub mine_radius: f32,
    /// How far a mine's blast reaches, in metres.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub mine_blast: f32,
    /// A mine's knockback at 0%, in metres per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub mine_knockback: f32,
    /// Its upward launch as a share of the knockback.
    #[reflect_attr(min = 0.0, speed = 0.01)]
    pub mine_lift: f32,
    /// Percent a mine adds to the meter.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub mine_damage: f32,
    /// Seconds between mines.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub mine_cooldown: f32,
    /// How far the gravity well is thrown, in metres.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub well_range: f32,
    /// How far the well pulls and bursts, in metres.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub well_radius: f32,
    /// Seconds the well pulls for.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub well_time: f32,
    /// How hard the well pulls, in metres per second squared.
    #[reflect_attr(min = 0.0, speed = 0.5)]
    pub well_pull: f32,
    /// Percent the well's burst adds to the meter.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub well_damage: f32,
    /// The burst's knockback at 0%, in metres per second.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub well_knockback: f32,
    /// Seconds between wells.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub well_cooldown: f32,

    #[serde(skip)]
    #[reflect_skip]
    pub(crate) boot_cooldown_remaining: f32,
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) hook_cooldown_remaining: f32,
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) boost_cooldown_remaining: f32,
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) mine_cooldown_remaining: f32,
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) well_cooldown_remaining: f32,
    /// Seconds until every dodge is back: each one spent adds its cooldown.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) dodge_cooldown_remaining: f32,
    /// Seconds into the dodge, and the way it goes, while its dash or its
    /// immunity lasts.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) dodge_elapsed: Option<f32>,
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) dodge_direction: Vec3,
    /// The middle of its hull where the dodge began.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) dodge_from: Vec3,
    /// Real seconds left of the slow motion.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) slow_left: f32,
    /// Seconds since its last perfect dodge, for the HUD.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) since_perfect: f32,
    /// Seconds since the last kick landed, for the HUD.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) since_kick: f32,
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) boot: Boot,
    /// Where the boot's spring leaves the tank, and which way it points.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) boot_origin: Vec3,
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) boot_aim: Vec3,
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) hook: Hook,
    /// Where the hook line leaves the tank, for the HUD.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) hook_origin: Vec3,
    /// Whether the boost key was held last frame: it is
    /// modifier keys, which report no presses of their own.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) boost_held: bool,
}

impl Default for ComponentTankAbilities {
    fn default() -> Self {
        Self {
            boot_windup: 0.2,
            boot_range: 9.0,
            boot_extend_speed: 34.0,
            boot_retract_speed: 16.0,
            boot_radius: 0.6,
            boot_damage: 16.0,
            boot_knockback: 7.0,
            boot_hitstop: 0.07,
            boot_shake: 0.45,
            boot_cooldown: 1.5,
            hook_range: 18.0,
            hook_aim_assist: 5.0,
            hook_speed: 70.0,
            hook_cooldown: 3.0,
            hook_miss_cooldown: 0.8,
            hook_break_time: 0.6,
            hook_bounce: 0.55,
            hook_time_limit: 2.2,
            swing_radius: 5.5,
            reel_speed: 12.0,
            swing_stiffness: 60.0,
            swing_damping: 7.0,
            swing_max_acceleration: 70.0,
            swing_max_speed: 6.0,
            swing_height: 0.7,
            throw_strength: 0.45,
            throw_lift: 0.4,
            throw_damage: 12.0,
            dodge_speed: 24.0,
            dodge_time: 0.2,
            dodge_perfect_window: 0.18,
            perfect_slow_time: 0.4,
            perfect_slow_scale: 0.25,
            dodge_immunity: 0.3,
            dodge_cooldown: 1.4,
            boost_speed: 18.0,
            boost_lift: 11.0,
            boost_carry: 0.15,
            boost_cooldown: 1.0,
            first: Ability::Hook,
            second: Ability::Boot,
            third: Ability::Block,
            mine_count: 2,
            mine_arm_time: 0.6,
            mine_radius: 2.0,
            mine_blast: 4.5,
            mine_knockback: 10.0,
            mine_lift: 1.2,
            mine_damage: 20.0,
            mine_cooldown: 2.5,
            well_range: 16.0,
            well_radius: 7.0,
            well_time: 1.5,
            well_pull: 48.0,
            well_damage: 14.0,
            well_knockback: 10.0,
            well_cooldown: 9.0,
            boot_cooldown_remaining: 0.0,
            hook_cooldown_remaining: 0.0,
            boost_cooldown_remaining: 0.0,
            mine_cooldown_remaining: 0.0,
            well_cooldown_remaining: 0.0,
            dodge_cooldown_remaining: 0.0,
            dodge_elapsed: None,
            dodge_direction: Vec3::z(),
            dodge_from: Vec3::zeros(),
            slow_left: 0.0,
            since_perfect: f32::INFINITY,
            since_kick: f32::INFINITY,
            boot: Boot::Idle,
            boot_origin: Vec3::zeros(),
            boot_aim: Vec3::z(),
            hook: Hook::Idle,
            hook_origin: Vec3::zeros(),
            boost_held: false,
        }
    }
}

impl ComponentTankAbilities {
    pub(crate) fn slots(&self) -> [Ability; 3] {
        [self.first, self.second, self.third]
    }

    /// These abilities with their tuning and every runtime state as new: no
    /// cooldowns, no boot out, no hook.
    pub(crate) fn reset(&self) -> Self {
        let fresh = Self::default();
        Self {
            boot_cooldown_remaining: fresh.boot_cooldown_remaining,
            hook_cooldown_remaining: fresh.hook_cooldown_remaining,
            boost_cooldown_remaining: fresh.boost_cooldown_remaining,
            mine_cooldown_remaining: fresh.mine_cooldown_remaining,
            well_cooldown_remaining: fresh.well_cooldown_remaining,
            dodge_cooldown_remaining: fresh.dodge_cooldown_remaining,
            dodge_elapsed: fresh.dodge_elapsed,
            dodge_direction: fresh.dodge_direction,
            dodge_from: fresh.dodge_from,
            slow_left: fresh.slow_left,
            since_perfect: fresh.since_perfect,
            since_kick: fresh.since_kick,
            boot: fresh.boot,
            boot_origin: fresh.boot_origin,
            boot_aim: fresh.boot_aim,
            hook: fresh.hook,
            hook_origin: fresh.hook_origin,
            boost_held: fresh.boost_held,
            ..*self
        }
    }

    /// How fast the game runs now: slowed down after a perfect dodge, and
    /// back up to full speed over the last third of it.
    pub(crate) fn game_speed(&self) -> f32 {
        let left = self.slow_left / self.perfect_slow_time.max(1e-3);
        let back = (1.0 - left * 3.0).clamp(0.0, 1.0);
        let slow = self.perfect_slow_scale.clamp(0.05, 1.0);
        slow + (1.0 - slow) * back
    }

    /// How many of its `most` dodges the tank has left.
    pub(crate) fn dodges_left(&self, most: u32) -> u32 {
        if self.dodge_cooldown <= 0.0 {
            return most;
        }
        let spent = (self.dodge_cooldown_remaining / self.dodge_cooldown - 1e-3).ceil();
        most.saturating_sub(spent.max(0.0) as u32)
    }

    /// How many of its `most` dodges are back, with the share of the next.
    pub(crate) fn dodges_back(&self, most: u32) -> f32 {
        let left = self.dodges_left(most);
        if left == most {
            return most as f32;
        }
        let back = most as f32 - self.dodge_cooldown_remaining / self.dodge_cooldown;
        // Short of the next until it can be used.
        back.clamp(left as f32, left as f32 + 0.999)
    }

    fn swing_tuning(&self) -> SwingTuning {
        SwingTuning {
            radius: self.swing_radius,
            reel_speed: self.reel_speed,
            stiffness: self.swing_stiffness,
            damping: self.swing_damping,
            max_acceleration: self.swing_max_acceleration,
            max_speed: self.swing_max_speed,
        }
    }

    /// The far end of the hook line, while there is a line.
    pub(crate) fn hook_end(&self, scene: &Scene) -> Option<Vec3> {
        match self.hook {
            Hook::Idle => None,
            Hook::Flying { head, .. } | Hook::Retracting { head } => Some(head),
            Hook::Latched { target, .. } => target
                .game_object(scene)
                .map(|target| scene.world_transform(target).position + Vec3::y() * HOOK_HEIGHT),
        }
    }

    /// The swing, and how long it has lasted, while a tank is hooked.
    pub(crate) fn hook_swing(&self) -> Option<(Swing, f32)> {
        match self.hook {
            Hook::Latched { swing, elapsed, .. } => Some((swing, elapsed)),
            _ => None,
        }
    }

    /// How much of the swing's time is left, 1 to 0, while a tank is hooked.
    pub(crate) fn hook_time_left(&self) -> Option<f32> {
        match self.hook {
            Hook::Latched { elapsed, .. } if self.hook_time_limit > 0.0 => {
                Some((1.0 - elapsed / self.hook_time_limit).clamp(0.0, 1.0))
            }
            Hook::Latched { .. } => Some(0.0),
            _ => None,
        }
    }

    /// The boot, while it is out or winding up.
    pub(crate) fn boot_view(&self) -> Option<BootView> {
        let (direction, extent, winding) = match self.boot {
            Boot::Idle => return None,
            Boot::WindingUp { elapsed } => (
                self.boot_aim,
                0.0,
                Some((elapsed / self.boot_windup.max(1e-3)).clamp(0.0, 1.0)),
            ),
            Boot::Extending { direction, extent }
            | Boot::Retracting {
                direction, extent, ..
            } => (direction, extent, None),
        };
        Some(BootView {
            origin: self.boot_origin,
            head: self.boot_origin + direction * extent,
            direction,
            winding,
        })
    }
}

/// What a tank's abilities are asked for this frame, by the player's keys or
/// by the bot.
#[derive(Clone, Copy, Default)]
struct Requests {
    boot: bool,
    hook_held: bool,
    hook_pressed: bool,
    boost: bool,
    block: bool,
    mine: bool,
    well: bool,
    /// Which way the movement keys point, for the air boost.
    steer: Vec3,
    /// Which way a dodge goes.
    dodge: Vec3,
}

impl ComponentUpdate for ComponentTankAbilities {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        input: &Input,
    ) {
        if super::is_player(scene, game_object) {
            // Every frame, so nothing leaves the game slow.
            let real = resources.time.static_delta_time();
            let speed = this.write(scene, |abilities| {
                abilities.slow_left = (abilities.slow_left - real).max(0.0);
                abilities.game_speed()
            });
            resources.time.time_scale = speed.unwrap_or(1.0);
        }
        if crate::game_state::combat_paused(scene) {
            return;
        }
        // A won match only waits for its reset.
        if super::domination::winner(scene).is_some() {
            if super::is_player(scene, game_object) {
                finished_match(scene, resources, input);
            }
            return;
        }
        let dt = resources.time.delta_time().max(0.0);
        let Some(mut abilities) = this.read(scene, |abilities| *abilities) else {
            return;
        };
        let requests = match scene
            .read_component::<ComponentDummyDriver, _, _>(game_object, |driver| driver.mode)
        {
            Some(super::DummyMode::Bot) => bot_requests(scene, game_object, &abilities),
            Some(_) => return,
            None if input.action(RESET_ACTION).just_pressed() => {
                // Everything, this tank's abilities included, starts over.
                super::reset_round(scene);
                return;
            }
            None if input.action(RESPAWN_ACTION).just_pressed() => {
                super::respawn_now(scene, game_object);
                return;
            }
            None => {
                let boost_held = input.action(BOOST_ACTION).pressed();
                for (index, action) in CHANGE_ACTIONS.into_iter().enumerate() {
                    if input.action(action).just_pressed() {
                        let slots = loadout::change(abilities.slots(), index);
                        [abilities.first, abilities.second, abilities.third] = slots;
                    }
                }
                let slots = abilities.slots();
                let slot = |ability| slots.iter().position(|&other| other == ability);
                let pressed = |ability| {
                    slot(ability).is_some_and(|i| input.action(SLOT_ACTIONS[i]).just_pressed())
                };
                let held = |ability| {
                    slot(ability).is_some_and(|i| input.action(SLOT_ACTIONS[i]).pressed())
                };
                let requests = Requests {
                    boot: pressed(Ability::Boot),
                    hook_held: held(Ability::Hook),
                    hook_pressed: pressed(Ability::Hook),
                    boost: (boost_held && !abilities.boost_held)
                        || input.action(BOOST_ACTION).just_pressed(),
                    block: held(Ability::Block),
                    mine: pressed(Ability::Mine),
                    well: pressed(Ability::Well),
                    steer: vec3(input.axis("move_right"), 0.0, input.axis("move_forward")),
                    dodge: match drive::quick(scene, game_object) {
                        Some(_) if drive::keys(input) != Vec3::zeros() => {
                            flatten_xz(drive::keys(input))
                        }
                        Some(_) => {
                            flatten_xz(scene.world_transform(game_object).rotation * Vec3::z())
                        }
                        None => dodge_direction(
                            scene.world_transform(game_object).rotation,
                            input.axis("move_forward"),
                            input.axis("move_right"),
                        ),
                    },
                };
                abilities.boost_held = boost_held;
                requests
            }
        };
        for cooldown in [
            &mut abilities.boot_cooldown_remaining,
            &mut abilities.hook_cooldown_remaining,
            &mut abilities.boost_cooldown_remaining,
            &mut abilities.mine_cooldown_remaining,
            &mut abilities.well_cooldown_remaining,
            &mut abilities.dodge_cooldown_remaining,
        ] {
            *cooldown = (*cooldown - dt).max(0.0);
        }
        abilities.since_kick += dt;
        abilities.since_perfect += dt;
        abilities.hook_origin = hook_origin(scene, game_object);

        let stance = scene
            .read_component::<ComponentKnockout, _, _>(game_object, |knockout| {
                knockout.state.stance
            })
            .unwrap_or_default();
        if stance != Stance::Upright {
            abilities.dodge_elapsed = None;
            // Down or out: the boot springs back and the hook lets go; only
            // the air boost works.
            if let Boot::WindingUp { .. } = abilities.boot {
                abilities.boot = Boot::Idle;
            }
            if let Boot::Extending { direction, extent } = abilities.boot {
                abilities.boot = Boot::Retracting {
                    direction,
                    extent,
                    hold: 0.0,
                };
            }
            update_boot(scene, game_object, &mut abilities, dt);
            release_hook(scene, &mut abilities);
            if requests.boost && matches!(stance, Stance::KnockedDown { .. }) {
                air_boost(scene, game_object, &mut abilities, requests.steer);
            }
            let _ = this.write(scene, |component| *component = abilities);
            return;
        }

        let blocking = scene
            .write_component::<ComponentKnockout, _>(game_object, |knockout| {
                knockout.state.shield.up = requests.block;
                knockout.state.is_blocking()
            })
            .unwrap_or(false);
        if requests.boot
            && !blocking
            && abilities.boot_cooldown_remaining <= 0.0
            && matches!(abilities.boot, Boot::Idle)
        {
            abilities.boot = Boot::WindingUp { elapsed: 0.0 };
            abilities.boot_cooldown_remaining = abilities.boot_cooldown;
        }
        update_boot(scene, game_object, &mut abilities, dt);
        update_hook(
            scene,
            game_object,
            &mut abilities,
            requests.hook_held,
            requests.hook_pressed,
            dt,
        );
        if requests.mine && !blocking && abilities.mine_cooldown_remaining <= 0.0 {
            drop_mine(scene, game_object, &abilities);
            abilities.mine_cooldown_remaining = abilities.mine_cooldown;
        }
        if requests.well && !blocking && abilities.well_cooldown_remaining <= 0.0 {
            throw_well(scene, game_object, &abilities);
            abilities.well_cooldown_remaining = abilities.well_cooldown;
        }
        if requests.boost && abilities.dodges_left(drive::dodges(scene, game_object)) > 0 {
            abilities.dodge_elapsed = Some(0.0);
            abilities.dodge_direction = requests.dodge;
            abilities.dodge_from = super::hull_center(scene, game_object);
            abilities.dodge_cooldown_remaining += abilities.dodge_cooldown;
            // A quick tank comes out of its dodge driving that way.
            if let Some(quick) = drive::quick(scene, game_object) {
                drive::push(scene, game_object, requests.dodge * quick.speed);
            }
            let behind = scene.world_transform(game_object).position - requests.dodge * 1.4;
            crate::combat_vfx::spawn_impact(scene, behind + Vec3::y() * 0.3, false);
        } else {
            update_dodge(scene, game_object, &mut abilities, dt);
        }
        let _ = this.write(scene, |component| *component = abilities);
    }
}

/// Plays again or leaves, as the player picks under a finished match.
fn finished_match(scene: &mut Scene, resources: &mut Resources, input: &Input) {
    let again = input.action(RESET_ACTION).just_pressed()
        || input.action("menu_confirm").just_pressed()
        || input.hud_clicked(super::hud::AGAIN_BUTTON);
    let leave =
        input.action(LEAVE_ACTION).just_pressed() || input.hud_clicked(super::hud::LEAVE_BUTTON);
    if again {
        super::reset_round(scene);
    } else if leave {
        let click = crate::match_sounds::click(scene, resources);
        crate::match_sounds::quit_after(scene, resources, click);
    }
}

/// Which way a tank turned `rotation` dodges: the way its movement keys
/// drive it, sideways for the turning keys, and forward with none held.
pub(crate) fn dodge_direction(rotation: UnitQuaternion<f32>, forward: f32, right: f32) -> Vec3 {
    let ahead = flatten_xz(rotation * Vec3::z());
    let side = vec3(ahead.z, 0.0, -ahead.x);
    match flatten_xz(ahead * forward + side * right) {
        none if none == Vec3::zeros() => ahead,
        direction => direction,
    }
}

/// Dashes the dodging `tank` on by a frame, stopping at walls. It moves the
/// tank and nothing else: whoever it runs into feels nothing.
fn update_dodge(
    scene: &mut Scene,
    tank: GameObject,
    abilities: &mut ComponentTankAbilities,
    dt: f32,
) {
    let Some(elapsed) = abilities.dodge_elapsed else {
        return;
    };
    if elapsed < abilities.dodge_time {
        let mut pose = scene.world_transform(tank);
        let rotation = pose.rotation;
        pose.rotation = level_rotation(&rotation);
        let step = dt.min(abilities.dodge_time - elapsed);
        let dash = abilities.dodge_direction * abilities.dodge_speed * step;
        let (movement, _) = sweep_hull(scene, &pose, dash);
        place(scene, tank, pose.position + movement, rotation);
    }
    let elapsed = elapsed + dt;
    let lasts = abilities.dodge_time.max(abilities.dodge_immunity);
    abilities.dodge_elapsed = (elapsed < lasts).then_some(elapsed);
}

/// What the bot asks of its abilities.
fn bot_requests(
    scene: &mut Scene,
    tank: GameObject,
    abilities: &ComponentTankAbilities,
) -> Requests {
    let mut requests = Requests {
        boost: bot::must_recover(scene, tank),
        steer: bot::way_back(scene, tank),
        ..Default::default()
    };
    let Some(driver) = scene.read_component::<ComponentDummyDriver, _, _>(tank, |driver| *driver)
    else {
        return requests;
    };
    if let Some(away) = bot::dodge(scene, tank, &driver) {
        requests.boost = true;
        requests.dodge = away;
    }
    let Some((target, range)) = bot::target(scene, tank) else {
        return requests;
    };
    if driver.ability_wait.is_none_or(|wait| wait > 0.0) {
        return requests;
    }
    let to = scene.world_transform(target).position;
    // A well for a crowd, and a mine for whoever follows it closely.
    let crowd = enemies_of(scene, tank)
        .into_iter()
        .filter(|&enemy| {
            (scene.world_transform(enemy).position - to)
                .xz()
                .magnitude()
                < abilities.well_radius
        })
        .count();
    // One at a time, then it waits, about as long as its pause.
    if range <= driver.boot_range && abilities.boot_cooldown_remaining <= 0.0 {
        requests.boot = true;
    } else if crowd > 1
        && range > 6.0
        && range < abilities.well_range
        && abilities.well_cooldown_remaining <= 0.0
    {
        requests.well = true;
    } else if range < 9.0 && mines_of(scene, tank).is_empty() {
        requests.mine = abilities.mine_cooldown_remaining <= 0.0;
    }
    if requests.boot || requests.well || requests.mine {
        let share = 0.7 + 0.6 * bot::roll(scene, tank, (driver.clock * 10.0) as u32);
        let _ = scene.write_component::<ComponentDummyDriver, _>(tank, |driver| {
            driver.ability_wait = Some(driver.ability_pause * share);
        });
    }
    requests
}

/// Where the hook line leaves `tank`: its gun's muzzle, or above its centre.
fn hook_origin(scene: &Scene, tank: GameObject) -> Vec3 {
    let barrel = scene
        .read_component::<ComponentTankController, _, _>(tank, |controller| {
            (controller.barrel, controller.muzzle_offset)
        })
        .and_then(|(barrel, offset)| barrel.game_object(scene).map(|barrel| (barrel, offset)));
    match barrel {
        Some((barrel, offset)) => {
            let transform = scene.world_transform(barrel);
            transform.position + flatten_xz(transform.forward()) * offset
        }
        None => scene.world_transform(tank).position + Vec3::y() * HOOK_HEIGHT,
    }
}

/// The point `tank` aims at: the player's crosshair, for a bot the enemy it
/// fights, or straight ahead.
pub(super) fn aim_point(scene: &Scene, tank: GameObject, range: f32) -> Vec3 {
    let pose = scene.world_transform(tank);
    if !super::is_player(scene, tank) {
        if let Some((target, _)) = bot::target(scene, tank) {
            return scene.world_transform(target).position;
        }
    }
    scene
        .read_component::<ComponentTankController, _, _>(tank, |controller| controller.crosshair)
        .and_then(|crosshair| crosshair.game_object(scene))
        .map(|crosshair| scene.world_transform(crosshair).position)
        .unwrap_or_else(|| pose.position + flatten_xz(pose.rotation * Vec3::z()) * range)
}

/// Where the boot's spring is anchored on `tank` when it points along
/// `direction`.
fn boot_anchor(scene: &Scene, tank: GameObject, direction: Vec3) -> Vec3 {
    scene.world_transform(tank).position + direction * BOOT_ANCHOR + Vec3::y() * BOOT_HEIGHT
}

/// The way the boot points from `tank`: at the cursor, or straight ahead.
fn boot_direction(scene: &Scene, tank: GameObject, range: f32) -> Vec3 {
    let center = scene.world_transform(tank).position;
    let direction = flatten_xz(aim_point(scene, tank, range) - center);
    if direction == Vec3::zeros() {
        flatten_xz(scene.world_transform(tank).rotation * Vec3::z())
    } else {
        direction
    }
}

/// The hit a kick deals.
pub(crate) fn kick(abilities: &ComponentTankAbilities, direction: Vec3) -> Hit {
    Hit {
        damage: abilities.boot_damage,
        knockback: abilities.boot_knockback,
        direction,
        hitstop: abilities.boot_hitstop,
        shake: abilities.boot_shake,
        ..Default::default()
    }
}

/// Winds the boot up, springs it out or back by a frame, kicking the first
/// tank with a meter it reaches and springing back from a wall.
fn update_boot(
    scene: &mut Scene,
    tank: GameObject,
    abilities: &mut ComponentTankAbilities,
    dt: f32,
) {
    match abilities.boot {
        Boot::Idle => {}
        Boot::WindingUp { elapsed } => {
            // The spring compresses, still following the aim, then fires.
            let direction = boot_direction(scene, tank, abilities.boot_range);
            abilities.boot_aim = direction;
            abilities.boot_origin = boot_anchor(scene, tank, direction);
            let elapsed = elapsed + dt;
            abilities.boot = if elapsed >= abilities.boot_windup {
                Boot::Extending {
                    direction,
                    extent: 0.0,
                }
            } else {
                Boot::WindingUp { elapsed }
            };
        }
        Boot::Extending { direction, extent } => {
            let origin = boot_anchor(scene, tank, direction);
            abilities.boot_origin = origin;
            let to = (extent + abilities.boot_extend_speed.max(0.1) * dt).min(abilities.boot_range);
            let others = enemies_of(scene, tank);
            let targets: Vec<_> = others
                .iter()
                .map(|&other| (scene.world_transform(other).position, BOOT_TARGET_RADIUS))
                .collect();
            let hit = boot_hit(
                origin,
                direction,
                extent,
                to,
                abilities.boot_radius,
                &targets,
            );
            // A wall stops the boot short of anything behind it.
            let wall = wall_distance(scene, origin, direction, to);
            abilities.boot = match (hit, wall) {
                (Some((index, at)), wall) if wall.is_none_or(|wall| at <= wall) => {
                    land_kick(scene, tank, others[index], abilities, origin, direction, at);
                    Boot::Retracting {
                        direction,
                        extent: at,
                        hold: BOOT_HOLD,
                    }
                }
                (_, Some(wall)) => {
                    crate::combat_vfx::spawn_impact(scene, origin + direction * wall, false);
                    Boot::Retracting {
                        direction,
                        extent: wall,
                        hold: BOOT_HOLD,
                    }
                }
                _ if to >= abilities.boot_range => Boot::Retracting {
                    direction,
                    extent: to,
                    hold: BOOT_HOLD,
                },
                _ => Boot::Extending {
                    direction,
                    extent: to,
                },
            };
        }
        Boot::Retracting {
            direction,
            extent,
            hold,
        } => {
            abilities.boot_origin = boot_anchor(scene, tank, direction);
            abilities.boot = if hold > 0.0 {
                Boot::Retracting {
                    direction,
                    extent,
                    hold: hold - dt,
                }
            } else {
                let extent = extent - abilities.boot_retract_speed.max(0.1) * dt;
                if extent <= 0.0 {
                    Boot::Idle
                } else {
                    Boot::Retracting {
                        direction,
                        extent,
                        hold: 0.0,
                    }
                }
            };
        }
    }
}

/// A kick lands on `target`: the hit, a hit-stop and shake on both tanks,
/// and a burst at the impact.
fn land_kick(
    scene: &mut Scene,
    tank: GameObject,
    target: GameObject,
    abilities: &mut ComponentTankAbilities,
    origin: Vec3,
    direction: Vec3,
    at: f32,
) {
    let hit = Hit {
        attack: Some(Attack::new(scene, tank, Cause::Ability(Ability::Boot))),
        ..kick(abilities, direction)
    };
    strike(scene, target, hit);
    let hitstop = abilities.boot_hitstop;
    let shake = abilities.boot_shake * 0.8;
    let _ = scene.write_component::<ComponentKnockout, _>(tank, |knockout| {
        knockout.hitstop = knockout.hitstop.max(hitstop);
        knockout.shake = knockout.shake.max(shake);
    });
    abilities.since_kick = 0.0;
    let point = origin + direction * (at + abilities.boot_radius);
    let side = vec3(-direction.z, 0.0, direction.x);
    for offset in [
        Vec3::zeros(),
        side * 0.5 + Vec3::y() * 0.3,
        -side * 0.5 + Vec3::y() * 0.2,
        direction * 0.6 + Vec3::y() * 0.5,
    ] {
        crate::combat_vfx::spawn_impact(scene, point + offset, true);
    }
    crate::combat_vfx::spawn_impact(scene, point - Vec3::y() * 0.6, false);
}

/// A burst out of a tumble, once per tumble: along the movement keys, or at
/// the cursor when none is held.
fn air_boost(
    scene: &mut Scene,
    tank: GameObject,
    abilities: &mut ComponentTankAbilities,
    steer: Vec3,
) {
    if abilities.boost_cooldown_remaining > 0.0 {
        return;
    }
    let spent = scene
        .read_component::<ComponentKnockout, _, _>(tank, |knockout| knockout.boosted)
        .unwrap_or(true);
    if spent {
        return;
    }
    // A quick tank spends one of its dodges on it.
    if drive::quick(scene, tank).is_some() {
        if abilities.dodges_left(drive::dodges(scene, tank)) == 0 {
            return;
        }
        abilities.dodge_cooldown_remaining += abilities.dodge_cooldown;
    }
    let mut direction = flatten_xz(steer);
    if direction == Vec3::zeros() {
        direction = flatten_xz(aim_point(scene, tank, 1.0) - scene.world_transform(tank).position);
    }
    let velocity = body_velocity(scene, tank) * abilities.boost_carry.clamp(0.0, 1.0)
        + direction * abilities.boost_speed
        + Vec3::y() * abilities.boost_lift;
    ComponentRigidBody::set_linear_velocity(scene, tank, velocity);
    let _ = scene.write_component::<ComponentKnockout, _>(tank, |knockout| {
        knockout.boosted = true;
    });
    abilities.boost_cooldown_remaining = abilities.boost_cooldown;
    let position = scene.world_transform(tank).position;
    crate::combat_vfx::spawn_impact(scene, position - direction * 1.2 + Vec3::y() * 0.6, false);
    crate::combat_vfx::spawn_impact(scene, position - direction * 1.6 + Vec3::y() * 0.4, true);
}

/// The tank with a meter nearest `aim` within the hook's aim assist and
/// range of `tank`, that the hook could latch onto now.
fn hook_target(
    scene: &Scene,
    tank: GameObject,
    origin: Vec3,
    aim: Vec3,
    abilities: &ComponentTankAbilities,
) -> Option<GameObject> {
    let center = scene.world_transform(tank).position;
    enemies_of(scene, tank)
        .into_iter()
        .filter_map(|other| {
            let position = scene.world_transform(other).position;
            let hookable = scene
                .read_component::<ComponentKnockout, _, _>(other, |knockout| {
                    let state = &knockout.state;
                    !state.is_immune()
                        && !state.is_invulnerable()
                        && matches!(state.stance, Stance::Upright | Stance::KnockedDown { .. })
                })
                .unwrap_or(false);
            let to_aim = (position - aim).xz().magnitude();
            (hookable
                && to_aim <= abilities.hook_aim_assist
                && (position - center).xz().magnitude() <= abilities.hook_range
                && line_clear(scene, origin, position + Vec3::y() * HOOK_HEIGHT))
            .then_some((other, to_aim))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(other, _)| other)
}

/// The angle `tank`'s turret points at on the ground, from +X towards +Z,
/// in radians, as a swing measures it.
fn turret_angle(scene: &Scene, tank: GameObject) -> Option<f32> {
    let turret = scene
        .read_component::<ComponentTankController, _, _>(tank, |controller| controller.turret)?
        .game_object(scene)?;
    let forward = flatten_xz(scene.world_transform(turret).rotation * Vec3::z());
    (forward != Vec3::zeros()).then(|| forward.z.atan2(forward.x))
}

/// Throws the hooked `target` along its swing, harder the higher its meter.
fn throw(
    scene: &mut Scene,
    tank: GameObject,
    target: GameObject,
    swing: &Swing,
    abilities: &mut ComponentTankAbilities,
) {
    // Back on its own feet for the throw to launch it.
    let rest_height = scene
        .write_component::<ComponentKnockout, _>(target, |knockout| {
            knockout.state.stance = Stance::Upright;
            knockout.state.immunity = 0.0;
            knockout.rest_height
        })
        .unwrap_or(0.0);
    let velocity = swing.velocity();
    let hit = Hit {
        attack: Some(Attack::new(scene, tank, Cause::Ability(Ability::Hook))),
        damage: abilities.throw_damage,
        knockback: velocity.magnitude() * abilities.throw_strength,
        direction: flatten_xz(velocity),
        lift: Some(abilities.throw_lift),
        launches: true,
        shake: 0.4,
        ..Default::default()
    };
    if !matches!(
        strike(scene, target, hit),
        Some(super::logic::Reaction::Launch(_))
    ) {
        // Somehow untouchable now: drop it where it is.
        knock_down(scene, target, Vec3::zeros(), 0.0);
    }
    let _ = scene.write_component::<ComponentKnockout, _>(target, |knockout| {
        knockout.rest_height = rest_height;
    });
    let at = scene.world_transform(target).position + Vec3::y() * HOOK_HEIGHT;
    flash(scene, FlashKind::Blast, at, at, 2.8, 0.25);
    crate::combat_vfx::spawn_impact(scene, at - flatten_xz(velocity), false);
    abilities.hook = Hook::Idle;
    abilities.hook_cooldown_remaining = abilities.hook_cooldown;
}

fn update_hook(
    scene: &mut Scene,
    tank: GameObject,
    abilities: &mut ComponentTankAbilities,
    held: bool,
    pressed: bool,
    dt: f32,
) {
    let origin = abilities.hook_origin;
    let center = scene.world_transform(tank).position;
    match abilities.hook {
        Hook::Idle => {
            if pressed && abilities.hook_cooldown_remaining <= 0.0 {
                let aim = aim_point(scene, tank, abilities.hook_range);
                let target = hook_target(scene, tank, origin, aim, abilities);
                // A miss flies to the aim point, or to the end of the range.
                let reach = flatten_xz(aim - center) * abilities.hook_range;
                let aim = if (aim - center).xz().magnitude() <= abilities.hook_range {
                    aim + Vec3::y() * HOOK_HEIGHT
                } else {
                    center + reach + Vec3::y() * HOOK_HEIGHT
                };
                abilities.hook = Hook::Flying {
                    target: target.map(|target| GameObjectRef::new(scene.uuid(target))),
                    head: origin,
                    aim,
                };
            }
        }
        Hook::Flying { target, head, aim } => {
            let goal = target
                .and_then(|target| target.game_object(scene))
                .map(|target| scene.world_transform(target).position + Vec3::y() * HOOK_HEIGHT);
            let end = goal.unwrap_or(aim);
            let step = abilities.hook_speed.max(0.1) * dt;
            let to_end = end - head;
            let head = if to_end.magnitude() <= step {
                end
            } else {
                head + to_end.normalize() * step
            };
            let out_of_range = (head - center).xz().magnitude() > abilities.hook_range * 1.25;
            if !held || out_of_range || !line_clear(scene, origin, head) {
                abilities.hook = Hook::Retracting { head };
                abilities.hook_cooldown_remaining = abilities.hook_miss_cooldown;
            } else if let (Some(target), Some(goal)) = (target, goal) {
                if (goal - head).magnitude() <= LATCH_DISTANCE {
                    latch(scene, tank, abilities, target);
                } else {
                    abilities.hook = Hook::Flying {
                        target: Some(target),
                        head,
                        aim,
                    };
                }
            } else if (end - head).magnitude() <= 1e-3 {
                abilities.hook = Hook::Retracting { head };
                abilities.hook_cooldown_remaining = abilities.hook_miss_cooldown;
            } else {
                abilities.hook = Hook::Flying { target, head, aim };
            }
        }
        Hook::Retracting { head } => {
            let step = abilities.hook_speed.max(0.1) * 1.5 * dt;
            let back = origin - head;
            abilities.hook = if back.magnitude() <= step {
                Hook::Idle
            } else {
                Hook::Retracting {
                    head: head + back.normalize() * step,
                }
            };
        }
        Hook::Latched {
            target,
            mut swing,
            elapsed,
            blocked,
        } => {
            let Some(target_object) = target.game_object(scene) else {
                abilities.hook = Hook::Idle;
                return;
            };
            let still_hooked = scene
                .read_component::<ComponentKnockout, _, _>(target_object, |knockout| {
                    knockout.state.stance == Stance::Hooked
                })
                .unwrap_or(false);
            if !still_hooked {
                abilities.hook = Hook::Idle;
                return;
            }
            let elapsed = elapsed + dt;
            if hook_lets_go(
                held,
                elapsed,
                abilities.hook_time_limit,
                blocked,
                abilities.hook_break_time,
            ) {
                // Let go, or the line snapped: thrown along the swing.
                throw(scene, tank, target_object, &swing, abilities);
                return;
            }
            let from = scene.world_transform(target_object);
            // The hooked tank chases the way the turret points, round the
            // player, as fast as the turret turns it.
            let target_angle = turret_angle(scene, tank).unwrap_or(swing.angle);
            swing.follow(target_angle, dt, &abilities.swing_tuning());
            // A wall in its way stops it there: it slams into it, bounces
            // along the circle and swings on.
            let level = Transform::from_components(
                from.position,
                level_rotation(&from.rotation),
                from.scale,
            );
            let mut wanted = center + swing.offset() - from.position;
            wanted.y = 0.0;
            let (movement, contact) = sweep_hooked(scene, &level, wanted);
            let mut position = from.position + vec3(movement.x, 0.0, movement.z);
            if let Some(normal) = contact {
                let speed = -swing.velocity().dot(&normal);
                swing.collide(position - center, normal, abilities.hook_bounce);
                let point = position - normal * 1.2 + Vec3::y() * HOOK_HEIGHT;
                slam(scene, target_object, speed, point);
            }
            let lift = HOOK_LIFT_SPEED * dt;
            let height = center.y + abilities.swing_height;
            position.y += (height - from.position.y).clamp(-lift, lift);
            // Only cover that stays between the two tanks breaks the line.
            let clear = line_clear(scene, origin, position + Vec3::y() * HOOK_HEIGHT);
            let blocked = if clear { 0.0 } else { blocked + dt };
            // Nose along the swing, banked into it.
            let tangent = flatten_xz(swing.velocity());
            let yaw = if tangent == Vec3::zeros() {
                crate::hull::rotation_yaw(&from.rotation)
            } else {
                tangent.x.atan2(tangent.z)
            };
            let bank = (swing.angular_speed * 0.08).clamp(-0.5, 0.5);
            let rotation = UnitQuaternion::from_euler_angles(0.0, yaw, 0.0)
                * UnitQuaternion::from_euler_angles(0.0, 0.0, bank);
            place(scene, target_object, position, rotation);
            abilities.hook = Hook::Latched {
                target,
                swing,
                elapsed,
                blocked,
            };
        }
    }
}

/// Moves a hooked tank at `from` by `wanted`, stopping at walls, and returns
/// the movement it managed and the normal of the wall it ran into. Turning
/// along the swing can press a corner into a wall. The sweep then starts
/// inside it and refuses every move, so one that leads off the wall is let
/// through.
pub(crate) fn sweep_hooked(scene: &Scene, from: &Transform, wanted: Vec3) -> (Vec3, Option<Vec3>) {
    match sweep_hull(scene, from, wanted) {
        (_, Some(normal)) if normal.dot(&wanted) >= 0.0 => (wanted, None),
        swept => swept,
    }
}

/// Latches the hook onto `target`: it leaves physics, if it was tumbling,
/// and starts its swing round `tank` at rest.
fn latch(
    scene: &mut Scene,
    tank: GameObject,
    abilities: &mut ComponentTankAbilities,
    target: GameObjectRef,
) {
    let Some(target_object) = target.game_object(scene) else {
        abilities.hook = Hook::Idle;
        return;
    };
    let height = scene.world_transform(target_object).position.y;
    let Some(knockout) = scene.write_component::<ComponentKnockout, _>(target_object, |knockout| {
        if knockout.state.is_upright() {
            knockout.rest_height = height;
        }
        knockout.state.stance = Stance::Hooked;
        knockout.knockback = Vec3::zeros();
        knockout.clone()
    }) else {
        abilities.hook = Hook::Idle;
        return;
    };
    super::set_body_type(
        scene,
        target_object,
        calyx_engine::component::RigidBodyType::KinematicPositionBased,
        &knockout,
    );
    let center = scene.world_transform(tank).position;
    let position = scene.world_transform(target_object).position;
    abilities.hook = Hook::Latched {
        target,
        swing: Swing::starting_at(center, position),
        elapsed: 0.0,
        blocked: 0.0,
    };
    let point = position + Vec3::y() * HOOK_HEIGHT;
    flash(scene, FlashKind::Blast, point, point, 2.2, 0.2);
    crate::combat_vfx::spawn_impact(scene, point, true);
    for hit in [tank, target_object] {
        let _ = scene.write_component::<ComponentKnockout, _>(hit, |knockout| {
            knockout.shake = knockout.shake.max(0.25);
        });
    }
}

/// Drops whatever `tank`'s hook holds.
pub(super) fn let_go(scene: &mut Scene, tank: GameObject) {
    let abilities = scene.read_component::<ComponentTankAbilities, _, _>(tank, |a| *a);
    if let Some(mut abilities) = abilities {
        release_hook(scene, &mut abilities);
    }
}

/// Lets go of whatever the hook holds: a held tank drops, tumbling, as it
/// was going.
fn release_hook(scene: &mut Scene, abilities: &mut ComponentTankAbilities) {
    match abilities.hook {
        Hook::Latched { target, swing, .. } => {
            if let Some(target) = target.game_object(scene) {
                knock_down(scene, target, swing.velocity(), DROP_SPIN);
            }
            abilities.hook = Hook::Idle;
            abilities.hook_cooldown_remaining = abilities.hook_cooldown;
        }
        Hook::Flying { head, .. } => abilities.hook = Hook::Retracting { head },
        Hook::Idle | Hook::Retracting { .. } => {}
    }
}

/// A child of `parent` drawing a unit cube at `size`, `offset` above it.
pub(super) fn cube(
    scene: &mut Scene,
    parent: GameObject,
    name: &str,
    offset: Vec3,
    size: Vec3,
    material: &str,
) {
    let object = scene.create(
        Some(ComponentID {
            name: name.into(),
            ..Default::default()
        }),
        Some(parent),
    );
    let pose = scene.world_transform(parent);
    scene.set_world_transform(
        object,
        Transform::from_components(pose.position + pose.rotation * offset, pose.rotation, size)
            .matrix(),
    );
    scene.add_component(
        object,
        ComponentMesh {
            mesh: AssetRef::from_id(CUBE_MESH.parse().expect("cube mesh id")),
            material: AssetRef::from_id(material.parse().expect("material id")),
            cast_shadows: false,
        },
    );
}

/// A new root object named `name` at `position` turned by `rotation`.
pub(super) fn spawn(
    scene: &mut Scene,
    name: &str,
    position: Vec3,
    rotation: UnitQuaternion<f32>,
) -> GameObject {
    let object = scene.create(
        Some(ComponentID {
            name: name.into(),
            ..Default::default()
        }),
        None,
    );
    scene.set_world_transform(
        object,
        Transform::from_components(position, rotation, vec3(1.0, 1.0, 1.0)).matrix(),
    );
    object
}

/// The mines `tank` has out, oldest first.
fn mines_of(scene: &Scene, tank: GameObject) -> Vec<GameObject> {
    let owner = scene.uuid(tank);
    let mut mines: Vec<_> = scene
        .objects_with::<ComponentBumperMine>()
        .filter_map(|mine| {
            scene
                .read_component::<ComponentBumperMine, _, _>(mine, |bumper| {
                    (bumper.owner.id() == owner).then_some((mine, bumper.age))
                })
                .flatten()
        })
        .collect();
    mines.sort_by(|a, b| b.1.total_cmp(&a.1));
    mines.into_iter().map(|(mine, _)| mine).collect()
}

/// Drops a bumper mine behind `tank`, taking away its oldest mines when it
/// already has as many as it may.
fn drop_mine(scene: &mut Scene, tank: GameObject, abilities: &ComponentTankAbilities) {
    let mines = mines_of(scene, tank);
    let spare = (mines.len() + 1).saturating_sub(abilities.mine_count.max(1) as usize);
    for &oldest in &mines[..spare] {
        scene.delete(oldest);
    }
    let pose = scene.world_transform(tank);
    let back = flatten_xz(pose.rotation * Vec3::z());
    let yaw =
        UnitQuaternion::from_euler_angles(0.0, crate::hull::rotation_yaw(&pose.rotation), 0.0);
    let mut position = pose.position - back * 2.4;
    position.y = super::ground_height(scene, position).unwrap_or(pose.position.y);
    let mine = spawn(scene, "Bumper Mine", position, yaw);
    cube(
        scene,
        mine,
        "Base",
        vec3(0.0, 0.08, 0.0),
        vec3(1.5, 0.16, 1.5),
        BLACK_MATERIAL,
    );
    cube(
        scene,
        mine,
        "Spring",
        vec3(0.0, 0.22, 0.0),
        vec3(0.6, 0.18, 0.6),
        METAL_MATERIAL,
    );
    cube(
        scene,
        mine,
        "Pad",
        vec3(0.0, 0.36, 0.0),
        vec3(1.2, 0.12, 1.2),
        YELLOW_MATERIAL,
    );
    scene.add_component(
        mine,
        ComponentBumperMine {
            owner: GameObjectRef::new(scene.uuid(tank)),
            arm_time: abilities.mine_arm_time,
            radius: abilities.mine_radius,
            blast: abilities.mine_blast,
            lift: abilities.mine_lift,
            knockback: abilities.mine_knockback,
            damage: abilities.mine_damage,
            age: 0.0,
        },
    );
}

/// Throws a gravity well at the point `tank` aims at, as far as it goes.
fn throw_well(scene: &mut Scene, tank: GameObject, abilities: &ComponentTankAbilities) {
    let center = scene.world_transform(tank).position;
    let offset = aim_point(scene, tank, abilities.well_range) - center;
    let offset = vec3(offset.x, 0.0, offset.z).cap_magnitude(abilities.well_range);
    let from = center + Vec3::y() * 1.5;
    let well = spawn(scene, "Gravity Well", from, UnitQuaternion::identity());
    for (name, size, material) in [
        ("Core", vec3(0.9, 0.9, 0.9), BLACK_MATERIAL),
        ("Band", vec3(1.15, 0.25, 1.15), METAL_MATERIAL),
    ] {
        cube(scene, well, name, Vec3::zeros(), size, material);
    }
    scene.add_component(
        well,
        ComponentGravityWell {
            owner: GameObjectRef::new(scene.uuid(tank)),
            from,
            to: center + offset + Vec3::y(),
            pull_time: abilities.well_time,
            radius: abilities.well_radius,
            pull: abilities.well_pull,
            damage: abilities.well_damage,
            knockback: abilities.well_knockback,
            ..Default::default()
        },
    );
}

/// PROTOTYPE (#610). A bumper mine: the next enemy to drive over it sets it
/// off, launching every enemy near it.
#[component(uuid = "abdeae08-f8db-4314-9e69-55fdc8c90c44", hooks(Update))]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Bumper Mine (prototype)")]
#[serde(default)]
pub struct ComponentBumperMine {
    pub owner: GameObjectRef,
    /// Seconds before it can go off.
    pub arm_time: f32,
    /// How close a tank must come to set it off, in metres.
    pub radius: f32,
    /// How far its blast reaches, in metres.
    pub blast: f32,
    /// Knockback at 0%, in metres per second.
    pub knockback: f32,
    /// Upward launch as a share of the knockback.
    pub lift: f32,
    /// Percent it adds to the meter.
    pub damage: f32,
    /// Seconds since it was dropped.
    pub age: f32,
}

impl Default for ComponentBumperMine {
    fn default() -> Self {
        Self {
            owner: Default::default(),
            arm_time: 0.6,
            radius: 2.0,
            blast: 4.5,
            knockback: 10.0,
            lift: 1.2,
            damage: 20.0,
            age: 0.0,
        }
    }
}

impl ComponentUpdate for ComponentBumperMine {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let dt = resources.time.delta_time().max(0.0);
        let Some(mine) = this.write(scene, |mine| {
            mine.age += dt;
            *mine
        }) else {
            return;
        };
        if mine.age < mine.arm_time {
            return;
        }
        let Some(owner) = mine.owner.game_object(scene) else {
            scene.delete(game_object);
            return;
        };
        let center = scene.world_transform(game_object).position;
        // The tanks near it, how far away, and whether each can set it off.
        let near: Vec<_> = enemies_of(scene, owner)
            .into_iter()
            .filter_map(|tank| {
                let offset = scene.world_transform(tank).position - center;
                let distance = offset.xz().magnitude();
                (distance <= mine.blast.max(mine.radius) && offset.y.abs() < 2.5)
                    .then_some((tank, offset, distance))
            })
            .collect();
        if !near
            .iter()
            .any(|(_, offset, distance)| *distance <= mine.radius && offset.y.abs() < 1.5)
        {
            return;
        }
        let attack = Attack::new(scene, owner, Cause::Ability(Ability::Mine));
        for (tank, offset, _) in near {
            let mut away = flatten_xz(offset);
            if away == Vec3::zeros() {
                away = -flatten_xz(scene.world_transform(tank).rotation * Vec3::z());
            }
            strike(
                scene,
                tank,
                Hit {
                    damage: mine.damage,
                    knockback: mine.knockback,
                    direction: away,
                    lift: Some(mine.lift),
                    launches: true,
                    hitstop: 0.06,
                    shake: 0.6,
                    attack: Some(attack),
                },
            );
        }
        flash(scene, FlashKind::Blast, center, center, mine.blast, 0.4);
        for offset in [
            Vec3::zeros(),
            vec3(0.9, 0.3, 0.0),
            vec3(-0.9, 0.2, 0.6),
            vec3(0.2, 0.6, -0.9),
        ] {
            crate::combat_vfx::spawn_impact(scene, center + offset + Vec3::y() * 0.4, true);
        }
        scene.delete(game_object);
    }
}
