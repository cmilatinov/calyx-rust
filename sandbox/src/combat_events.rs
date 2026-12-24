//! The shots, hits and kills the host tells its clients about. Snapshots
//! say how the tanks are, and these say what happened to them.
//!
//! A client plays the events at the time it shows the tanks at, so a round
//! leaves the barrel and hits the hull that are on its screen.

use crate::combat::{record_damage, record_kill, Combatant, KillEvent};
use crate::projectile::{spawn_round, ComponentProjectile};
use calyx_engine::net::NetMessage;
use calyx_engine::scene::{GameObject, GameObjectRef, Scene};
use calyx_engine::utils::{TypeUuid, Uuid};
use nalgebra::UnitQuaternion;
use nalgebra_glm::Vec3;
use serde::{Deserialize, Serialize};

/// What happened on the host by one time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TypeUuid)]
#[uuid = "e3b70d52-94af-4c18-b6e5-1f8a2d7c6093"]
pub(crate) struct CombatEvents {
    /// The host's time, in seconds.
    pub(crate) time: f64,
    pub(crate) events: Vec<CombatEvent>,
}

impl NetMessage for CombatEvents {}

/// An object by what it is called on every peer. The scene's own objects
/// have the same id everywhere, but each peer makes its own tanks.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum SharedObject {
    /// The tank of the player with this network id.
    Tank(u64),
    Scene(Uuid),
}

/// One side of a kill, with what to call it on a peer that no longer has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct SharedCombatant {
    object: SharedObject,
    name: String,
    team: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum CombatEvent {
    Fired {
        /// The host's number for the round.
        round: u32,
        shooter: Option<SharedObject>,
        /// The number of the player's input that fired it.
        input: u32,
        position: Vec3,
        rotation: UnitQuaternion<f32>,
        direction: Vec3,
        speed: f32,
        lifetime: f32,
        radius: f32,
    },
    /// The round hit a target or, without `target`, an obstacle.
    Impact {
        round: u32,
        position: Vec3,
        target: bool,
    },
    Damaged {
        target: SharedObject,
        shooter: SharedObject,
        amount: f32,
        max_health: f32,
    },
    Killed {
        killer: Option<SharedCombatant>,
        victim: SharedCombatant,
    },
}

/// What the host has yet to tell its clients.
#[derive(Clone, Debug, Default)]
pub(crate) struct CombatOutbox {
    /// The host's own network id while this peer hosts.
    pub(crate) host: Option<u64>,
    /// How many rounds were fired on this host.
    rounds: u32,
    pub(crate) events: Vec<CombatEvent>,
}

impl CombatOutbox {
    /// Tells the clients of `projectile`, fired at `position`, and returns
    /// its number.
    pub(crate) fn fired(
        &mut self,
        projectile: &ComponentProjectile,
        shooter: Option<SharedObject>,
        position: Vec3,
        rotation: UnitQuaternion<f32>,
    ) -> u32 {
        self.rounds = self.rounds.wrapping_add(1);
        self.events.push(CombatEvent::Fired {
            round: self.rounds,
            shooter,
            input: projectile.input,
            position,
            rotation,
            direction: projectile.direction,
            speed: projectile.speed,
            lifetime: projectile.lifetime_remaining,
            radius: projectile.radius,
        });
        self.rounds
    }
}

impl SharedCombatant {
    pub(crate) fn new(combatant: &Combatant, object: SharedObject) -> Self {
        Self {
            object,
            name: combatant.name.clone(),
            team: combatant.team,
        }
    }

    fn here(&self, scene: &Scene, players: &[(u64, GameObject)]) -> Combatant {
        match self.object.find(scene, players) {
            Some(object) => Combatant::of(scene, object),
            None => Combatant {
                id: match self.object {
                    SharedObject::Tank(_) => Uuid::nil(),
                    SharedObject::Scene(id) => id,
                },
                name: self.name.clone(),
                team: self.team,
            },
        }
    }
}

impl SharedObject {
    fn find(&self, scene: &Scene, players: &[(u64, GameObject)]) -> Option<GameObject> {
        match self {
            Self::Tank(owner) => players
                .iter()
                .find(|(player, _)| player == owner)
                .map(|(_, tank)| *tank),
            Self::Scene(id) => scene.find(*id),
        }
    }
}

impl CombatEvent {
    /// Makes this happen in a client's `scene`, whose tanks are `players`.
    pub(crate) fn play(&self, scene: &mut Scene, players: &[(u64, GameObject)]) {
        match self {
            Self::Fired {
                round,
                shooter,
                input,
                position,
                rotation,
                direction,
                speed,
                lifetime,
                radius,
            } => {
                let shooter = shooter.and_then(|shooter| shooter.find(scene, players));
                let projectile = ComponentProjectile {
                    direction: *direction,
                    speed: *speed,
                    lifetime_remaining: *lifetime,
                    radius: *radius,
                    shooter: shooter
                        .map(|shooter| GameObjectRef::new(scene.uuid(shooter)))
                        .unwrap_or_default(),
                    round: *round,
                    input: *input,
                    ..Default::default()
                };
                spawn_round(scene, *position, *rotation, projectile);
            }
            Self::Impact {
                round,
                position,
                target,
            } => {
                let hit = scene
                    .query::<ComponentProjectile>()
                    .find(|(_, projectile)| projectile.round == *round)
                    .map(|(object, _)| object);
                if let Some(object) = hit {
                    scene.delete(object);
                }
                let impact = crate::combat_vfx::spawn_impact(scene, *position, *target);
                crate::vision::refresh(scene, &[impact]);
            }
            Self::Damaged {
                target,
                shooter,
                amount,
                max_health,
            } => {
                let shooter = shooter.find(scene, players);
                if let Some(target) = target.find(scene, players) {
                    record_damage(scene, target, shooter, *amount, *max_health);
                }
            }
            Self::Killed { killer, victim } => {
                let event = KillEvent {
                    killer: killer.as_ref().map(|killer| killer.here(scene, players)),
                    victim: victim.here(scene, players),
                };
                record_kill(scene, &event);
            }
        }
    }
}
