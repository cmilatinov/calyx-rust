//! What the host tells its clients about the match: every tank and the match
//! itself, several times a second. A client shows these, and simulates only
//! its own tank ahead of them: see [`crate::prediction`].

use crate::combat::ComponentCombatStats;
use crate::game_state::{ComponentGameState, GamePhase};
use crate::health::ComponentHealth;
use crate::match_rules::{ComponentMatchRules, MatchEnd, MatchOutcome, MatchWinner};
use crate::projectile::ComponentProjectile;
use crate::session::ComponentRemoteTank;
use crate::spawn::ComponentRespawnState;
use crate::tank::ComponentTankController;
use calyx_engine::component::ComponentTransform;
use calyx_engine::math::Transform;
use calyx_engine::net::{GameChannel, NetMessage};
use calyx_engine::scene::{GameObject, Scene};
use calyx_engine::utils::{TypeUuid, Uuid};
use nalgebra::UnitQuaternion;
use nalgebra_glm::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Seconds between two snapshots.
pub(crate) const SNAPSHOT_PERIOD: f32 = 0.05;
/// How far behind the host a client shows the tanks, in seconds. With two
/// snapshots' time in hand there is one to move towards, even when one is
/// lost.
const SHOWN_DELAY: f64 = 2.0 * SNAPSHOT_PERIOD as f64;
/// Further off than this, in seconds, the shown time jumps to where it
/// should be.
const SHOWN_JUMP: f64 = 0.25;
/// The share of its error the shown time makes up for in a second.
const SHOWN_CORRECTION: f64 = 2.0;
/// Faster than any tank drives, in metres per second.
const FASTEST_DRIVE: f32 = 20.0;
/// Further than the host moves any tank in one frame, in metres, also when it
/// catches up on inputs that arrived late. A tank that covered more ground
/// than this and its drive was put somewhere else, as by a respawn.
const JUMP: f32 = 3.0;
/// How far two peers may disagree on a tank before it counts: in metres,
/// radians, seconds and metres per second.
const TOLERANCE: f32 = 0.01;

/// The match on the host at one time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TypeUuid)]
#[uuid = "a94c1e07-5d38-4b62-8f1a-37e6d0c2b985"]
pub(crate) struct MatchSnapshot {
    /// The host's time, in seconds.
    pub(crate) time: f64,
    game: Option<GameSnapshot>,
    rules: Option<RulesSnapshot>,
    pub(crate) tanks: Vec<TankSnapshot>,
    /// Everything else with health.
    targets: Vec<(Uuid, Condition)>,
}

impl NetMessage for MatchSnapshot {
    /// The next snapshot replaces a lost one, so none waits for it.
    fn channel(&self) -> GameChannel {
        GameChannel::Unreliable
    }
}

/// The host's [`ComponentGameState`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct GameSnapshot {
    phase: u32,
    previous_phase: u32,
    phase_elapsed: f32,
    match_time_remaining: f32,
    winning_team: u32,
    players_ready: bool,
}

/// The host's [`ComponentMatchRules`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct RulesSnapshot {
    elapsed: f32,
    outcome: Option<(Winner, bool)>,
}

/// A [`MatchWinner`] by player, since each peer has its own ids for the tanks.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Winner {
    Player(Option<u64>),
    Team(u32),
    Draw,
}

/// One player's tank on the host.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct TankSnapshot {
    /// The network id of the player.
    pub(crate) player: u64,
    /// The number of the player's last input the host is done with.
    pub(crate) last_input: u32,
    pub(crate) drive: TankDrive,
    condition: Condition,
    kills: u32,
    deaths: u32,
    assists: u32,
    score: u32,
}

/// The health and respawn of a tank or target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Condition {
    health: f32,
    dead: bool,
    alive: bool,
    respawn_remaining: f32,
    invulnerability_remaining: f32,
}

/// What a tank's inputs change of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct TankDrive {
    pub(crate) position: Vec3,
    pub(crate) rotation: UnitQuaternion<f32>,
    /// Relative to the hull.
    pub(crate) turret: UnitQuaternion<f32>,
    pub(crate) speed: f32,
    pub(crate) ammo: u32,
    pub(crate) fire_cooldown_remaining: f32,
    pub(crate) reload_remaining: f32,
}

impl MatchSnapshot {
    /// The match in `scene` at `time`, with the tank of each of `players`.
    pub(crate) fn of(scene: &Scene, time: f64, players: &[(u64, GameObject)]) -> Self {
        let player_of = |id| {
            let tank = scene.find(id);
            players
                .iter()
                .find(|(_, other)| Some(*other) == tank)
                .map(|(player, _)| *player)
        };
        let game = scene
            .query::<ComponentGameState>()
            .next()
            .map(|(_, state)| GameSnapshot {
                phase: state.phase,
                previous_phase: state.previous_phase,
                phase_elapsed: state.phase_elapsed,
                match_time_remaining: state.match_time_remaining,
                winning_team: state.winning_team,
                players_ready: state.players_ready,
            });
        let rules = crate::match_rules::match_rules(scene).map(|rules| RulesSnapshot {
            elapsed: rules.elapsed,
            outcome: rules.outcome.map(|outcome| {
                let winner = match outcome.winner {
                    MatchWinner::Player(id) => Winner::Player(player_of(id)),
                    MatchWinner::Team(team) => Winner::Team(team),
                    MatchWinner::Draw => Winner::Draw,
                };
                (winner, outcome.end == MatchEnd::KillLimit)
            }),
        });
        Self {
            time,
            game,
            rules,
            tanks: players
                .iter()
                .filter_map(|&(player, tank)| TankSnapshot::of(scene, player, tank))
                .collect(),
            targets: targets(scene, players)
                .into_iter()
                .map(|target| (scene.uuid(target), Condition::of(scene, target)))
                .collect(),
        }
    }

    /// Gives `scene` the host's phase, clock and result. `players` are the
    /// tanks here.
    pub(crate) fn show_match(&self, scene: &mut Scene, players: &[(u64, GameObject)]) {
        if let Some(game) = self.game {
            let objects: Vec<_> = scene.objects_with::<ComponentGameState>().collect();
            for object in objects {
                let _ = scene.write_component::<ComponentGameState, _>(object, |state| {
                    // What this player asked of the match is the host's to
                    // decide.
                    state.clear_one_shot_requests();
                    state.phase = game.phase;
                    state.previous_phase = game.previous_phase;
                    state.phase_elapsed = game.phase_elapsed;
                    state.match_time_remaining = game.match_time_remaining;
                    state.winning_team = game.winning_team;
                    state.players_ready = game.players_ready;
                });
            }
        }
        if self.game.is_some_and(|game| {
            matches!(
                GamePhase::from_u32(game.phase),
                GamePhase::MainMenu | GamePhase::Lobby
            )
        }) {
            // The host cleared its arena.
            let rounds: Vec<_> = scene.objects_with::<ComponentProjectile>().collect();
            for round in rounds {
                scene.delete(round);
            }
        }
        if let Some(rules) = self.rules {
            let outcome = rules.outcome.map(|(winner, by_kills)| MatchOutcome {
                winner: match winner {
                    Winner::Player(winner) => players
                        .iter()
                        .find(|(player, _)| Some(*player) == winner)
                        // A winner who left still won, but has no tank here.
                        .map_or(MatchWinner::Player(Uuid::nil()), |(_, tank)| {
                            MatchWinner::Player(scene.uuid(*tank))
                        }),
                    Winner::Team(team) => MatchWinner::Team(team),
                    Winner::Draw => MatchWinner::Draw,
                },
                end: if by_kills {
                    MatchEnd::KillLimit
                } else {
                    MatchEnd::TimeLimit
                },
            });
            let objects: Vec<_> = scene.objects_with::<ComponentMatchRules>().collect();
            for object in objects {
                let _ = scene.write_component::<ComponentMatchRules, _>(object, |component| {
                    component.elapsed = rules.elapsed;
                    component.outcome = outcome;
                });
            }
        }
    }

    /// Gives the targets in `scene` the health they have on the host, and
    /// removes the ones destroyed there.
    pub(crate) fn show_targets(&self, scene: &mut Scene, players: &[(u64, GameObject)]) {
        for target in targets(scene, players) {
            let id = scene.uuid(target);
            match self.targets.iter().find(|(other, _)| *other == id) {
                Some((_, condition)) => condition.show(scene, target),
                None => scene.delete(target),
            }
        }
    }

    pub(crate) fn tank(&self, player: u64) -> Option<&TankSnapshot> {
        self.tanks.iter().find(|tank| tank.player == player)
    }
}

impl TankSnapshot {
    fn of(scene: &Scene, player: u64, tank: GameObject) -> Option<Self> {
        let stats = scene
            .read_component::<ComponentCombatStats, _, _>(tank, Clone::clone)
            .unwrap_or_default();
        Some(Self {
            player,
            last_input: scene
                .read_component::<ComponentRemoteTank, _, _>(tank, |remote| remote.last_input)
                .unwrap_or_default(),
            drive: TankDrive::of(scene, tank)?,
            condition: Condition::of(scene, tank),
            kills: stats.kills,
            deaths: stats.deaths,
            assists: stats.assists,
            score: stats.score,
        })
    }

    /// The tank `share` of the way from here to `next`, which is `seconds`
    /// later. Only its pose is in between; the rest changes at `next`.
    fn towards(&self, next: &Self, share: f32, seconds: f32) -> Self {
        let (from, to) = (&self.drive, &next.drive);
        let driven = to.position - from.position;
        if driven.magnitude() > JUMP + FASTEST_DRIVE * seconds {
            return *self;
        }
        Self {
            drive: TankDrive {
                position: from.position + driven * share,
                rotation: from.rotation.nlerp(&to.rotation, share),
                turret: from.turret.nlerp(&to.turret, share),
                ..*from
            },
            ..*self
        }
    }

    /// Gives `tank` the health, respawn and score it has on the host.
    pub(crate) fn show_condition(&self, scene: &mut Scene, tank: GameObject) {
        self.condition.show(scene, tank);
        let _ = scene.write_component::<ComponentCombatStats, _>(tank, |stats| {
            stats.kills = self.kills;
            stats.deaths = self.deaths;
            stats.assists = self.assists;
            stats.score = self.score;
        });
    }
}

/// Everything in `scene` with health but the tanks of `players` and one that
/// waits for its place.
fn targets(scene: &Scene, players: &[(u64, GameObject)]) -> Vec<GameObject> {
    scene
        .objects_with::<ComponentHealth>()
        .filter(|object| players.iter().all(|(_, tank)| tank != object))
        .filter(|object| !crate::combat::is_tank_combatant(scene, *object))
        .collect()
}

impl Condition {
    fn of(scene: &Scene, object: GameObject) -> Self {
        let health = scene
            .read_component::<ComponentHealth, _, _>(object, |health| *health)
            .unwrap_or_default();
        let respawn = scene
            .read_component::<ComponentRespawnState, _, _>(object, |state| *state)
            .unwrap_or_default();
        Self {
            health: health.current_health,
            dead: health.dead,
            alive: respawn.alive && !respawn.death_requested,
            respawn_remaining: respawn.respawn_remaining,
            invulnerability_remaining: respawn.invulnerability_remaining,
        }
    }

    fn show(&self, scene: &mut Scene, object: GameObject) {
        let _ = scene.write_component::<ComponentHealth, _>(object, |health| {
            health.current_health = self.health;
            health.dead = self.dead;
        });
        let _ = scene.write_component::<ComponentRespawnState, _>(object, |state| {
            state.alive = self.alive;
            state.death_requested = false;
            state.respawn_requested = false;
            state.respawn_remaining = self.respawn_remaining;
            state.invulnerability_remaining = self.invulnerability_remaining;
        });
    }
}

impl TankDrive {
    pub(crate) fn of(scene: &Scene, tank: GameObject) -> Option<Self> {
        let controller =
            scene.read_component::<ComponentTankController, _, _>(tank, |component| *component)?;
        let transform = scene.world_transform(tank);
        let turret = controller.turret.game_object(scene);
        Some(Self {
            position: transform.position,
            rotation: transform.rotation,
            turret: turret.map_or_else(UnitQuaternion::identity, |turret| {
                scene.transform(turret).rotation
            }),
            speed: controller.speed,
            ammo: controller.ammo,
            fire_cooldown_remaining: controller.fire_cooldown_remaining,
            reload_remaining: controller.reload_remaining,
        })
    }

    /// Whether nobody could tell the two apart. Rounding alone makes them
    /// differ a little.
    pub(crate) fn agrees_with(&self, other: &Self) -> bool {
        let near = |a: f32, b: f32| (a - b).abs() < TOLERANCE;
        (self.position - other.position).magnitude() < TOLERANCE
            && self.rotation.angle_to(&other.rotation) < TOLERANCE
            && self.turret.angle_to(&other.turret) < TOLERANCE
            && self.ammo == other.ammo
            && near(self.speed, other.speed)
            && near(self.fire_cooldown_remaining, other.fire_cooldown_remaining)
            && near(self.reload_remaining, other.reload_remaining)
    }

    /// Puts `tank` where this is, with this speed, ammo and reload.
    pub(crate) fn show(&self, scene: &mut Scene, tank: GameObject) {
        let before = scene.world_transform(tank);
        if (before.position - self.position).magnitude() > JUMP {
            // It was put here, and its camera comes along.
            let pose = Transform::from_components(self.position, self.rotation, before.scale);
            crate::spawn::place_at(scene, tank, &pose);
        } else if before.position != self.position || before.rotation != self.rotation {
            let scale = scene.transform(tank).scale;
            let pose = Transform::from_components(self.position, self.rotation, before.scale);
            scene.set_world_transform(tank, pose.matrix());
            let _ = scene.write_component::<ComponentTransform, _>(tank, |component| {
                component.transform.scale = scale;
            });
        }
        let turret = scene
            .write_component::<ComponentTankController, _>(tank, |controller| {
                controller.speed = self.speed;
                controller.ammo = self.ammo;
                controller.fire_cooldown_remaining = self.fire_cooldown_remaining;
                controller.reload_remaining = self.reload_remaining;
                controller.turret
            })
            .and_then(|turret| turret.game_object(scene));
        if let Some(turret) = turret {
            let _ = scene.write_component::<ComponentTransform, _>(turret, |component| {
                component.transform.rotation = self.turret;
            });
        }
        if before.position != self.position {
            // Moving changes what this tank sees, or whether it is seen.
            crate::vision::refresh(scene, &[tank]);
        }
    }
}

/// The latest snapshots, and how far into them a client's view of the match
/// is.
#[derive(Clone, Debug, Default)]
pub(crate) struct SnapshotHistory {
    /// From the one shown last to the newest.
    snapshots: VecDeque<MatchSnapshot>,
    /// The host's time the tanks are shown at.
    shown: f64,
    /// Seconds since the newest snapshot arrived.
    newest_age: f64,
}

impl SnapshotHistory {
    /// Takes in a snapshot that arrived. One older than the newest came late,
    /// and is dropped. Returns whether it was taken.
    pub(crate) fn add(&mut self, snapshot: MatchSnapshot) -> bool {
        match self.newest() {
            Some(newest) if snapshot.time <= newest.time => return false,
            Some(_) => {}
            None => self.shown = snapshot.time - SHOWN_DELAY,
        }
        self.snapshots.push_back(snapshot);
        self.newest_age = 0.0;
        true
    }

    /// The host's time the match is shown at, with the last snapshot from
    /// before it. `None` before the first one arrived.
    pub(crate) fn shown(&self) -> Option<(f64, &MatchSnapshot)> {
        self.snapshots.front().map(|first| (self.shown, first))
    }

    pub(crate) fn newest(&self) -> Option<&MatchSnapshot> {
        self.snapshots.back()
    }

    /// Moves the view on by `dt` seconds. It runs a little fast or slow to
    /// stay [`SHOWN_DELAY`] behind the host, whatever the network's jitter.
    pub(crate) fn advance(&mut self, dt: f32) {
        let dt = f64::from(dt);
        self.shown += dt;
        self.newest_age += dt;
        let Some(newest) = self.newest() else {
            return;
        };
        let error = newest.time + self.newest_age - SHOWN_DELAY - self.shown;
        self.shown += if error.abs() > SHOWN_JUMP {
            error
        } else {
            error * (SHOWN_CORRECTION * dt).min(1.0)
        };
        while self
            .snapshots
            .get(1)
            .is_some_and(|next| next.time <= self.shown)
        {
            self.snapshots.pop_front();
        }
    }

    /// The tank of `player` as shown now: between the two snapshots around
    /// the shown time, or at the newest when no later one arrived.
    pub(crate) fn tank(&self, player: u64) -> Option<TankSnapshot> {
        let first = self.snapshots.front()?;
        let next = self
            .snapshots
            .get(1)
            .and_then(|next| Some((next, next.tank(player)?)));
        match (first.tank(player), next) {
            (Some(tank), Some((next, next_tank))) => {
                let seconds = next.time - first.time;
                let share = ((self.shown - first.time) / seconds).clamp(0.0, 1.0);
                Some(tank.towards(next_tank, share as f32, seconds as f32))
            }
            (Some(tank), None) | (None, Some((_, tank))) => Some(*tank),
            (None, None) => None,
        }
    }
}

#[cfg(test)]
mod tests;
