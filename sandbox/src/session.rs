//! Multiplayer sessions: hosting or joining one, and a tank for every player
//! in it.
//!
//! Each peer plays its scene's own tank, the one with the camera and the
//! HUD, so a session changes nothing about how the local player sees the
//! game. The host sends every peer the [`Roster`] whenever it changes, and
//! each peer keeps one more tank per other player in it.

use crate::combat::ComponentCombatStats;
use crate::combat_events::{CombatEvent, CombatEvents, CombatOutbox, SharedObject};
use crate::game_state::ComponentGameState;
use crate::hud::ComponentTankHud;
use crate::match_snapshot::{MatchSnapshot, SnapshotHistory, TankDrive, SNAPSHOT_PERIOD};
use crate::prediction::Prediction;
use crate::projectile::ComponentProjectile;
use crate::remote_input::drive_remote_players;
use crate::sandbox_message::{receive_from_host, receive_messages};
use crate::spawn::{free_spawn_point, join_team, ComponentRespawnState, SPAWN_TEAM_ANY};
use crate::tank::ComponentTankController;
use crate::tank_input::TankInput;
use calyx_engine::assets::{material::Material, AssetRef};
use calyx_engine::component::{
    component, ComponentCamera, ComponentEventContext, ComponentID, ComponentMesh, ComponentUpdate,
    HookTarget,
};
use calyx_engine::input::Input;
use calyx_engine::net::{NetEvent, NetMessage, Network};
use calyx_engine::registries::Registries;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, Prefab, Scene};
use calyx_engine::utils::{TypeUuid, Uuid};
use nalgebra::UnitQuaternion;
use nalgebra_glm::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::net::SocketAddr;

/// Where `--host` listens when it names no address.
const DEFAULT_HOST_ADDRESS: &str = "0.0.0.0:7777";
/// Sides players are dealt onto in turn.
const TEAMS: u32 = 2;

/// Runs the session of the scene it is in.
#[component(uuid = "3f6b1c0e-7a52-4d1b-9c38-5e2a8f04d7b1", hooks(Update))]
#[derive(Clone, Default)]
#[reflect_attr(name = "Tank Session")]
#[serde(default)]
pub struct ComponentTankSession {
    /// The tank other players drive. Its camera and crosshair are left out,
    /// since only the local player's are used.
    pub tank: AssetRef<Prefab>,
    /// Hull colours by [`RosterEntry::slot`]. A tank mesh wearing any of
    /// them is a coloured part.
    pub colors: Vec<AssetRef<Material>>,
    /// Whether the command line was acted on.
    #[serde(skip)]
    #[reflect_skip]
    launched: bool,
    #[serde(skip)]
    #[reflect_skip]
    roster: Roster,
    /// The local player's network id while this peer is a client, which
    /// shows the host's match instead of simulating its own.
    #[serde(skip)]
    #[reflect_skip]
    following: Option<u64>,
    /// What the host sent of its match.
    #[serde(skip)]
    #[reflect_skip]
    history: SnapshotHistory,
    /// What the local player's inputs did here, ahead of the host.
    #[serde(skip)]
    #[reflect_skip]
    prediction: Prediction,
    /// The host's events that are later than the time shown here.
    #[serde(skip)]
    #[reflect_skip]
    upcoming: VecDeque<CombatEvents>,
    /// What the host has yet to tell its clients. Written to in place, also
    /// while the session updates.
    #[serde(skip)]
    #[reflect_skip]
    outbox: CombatOutbox,
    /// Seconds since the host last sent its match.
    #[serde(skip)]
    #[reflect_skip]
    since_snapshot: f32,
}

/// Marks the tank of a player at another peer.
#[component(uuid = "b2d4f7a9-16c3-4e80-8f5d-90a7c1e6b342")]
#[derive(Clone, Copy, Default)]
#[reflect_attr(name = "Remote Tank")]
#[serde(default)]
pub struct ComponentRemoteTank {
    /// The network id of the player.
    pub player: u64,
    /// How much time the player's next inputs may add up to on the host, in
    /// seconds.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) time_left: f32,
    /// The number of the player's last input the host is done with.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) last_input: u32,
}

/// One player of a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct RosterEntry {
    /// The player's network id.
    player: u64,
    /// The player's place in the session, which sets their side and colour.
    /// A place is free again once its player left.
    slot: u32,
    /// The spawn point the player starts at, free when the host chose it.
    spawn: Uuid,
}

impl RosterEntry {
    fn team(&self) -> u32 {
        team_of(self.slot)
    }
}

fn team_of(slot: u32) -> u32 {
    slot % TEAMS
}

/// Every player of a session, sent by the host. Empty outside a session.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TypeUuid)]
#[uuid = "7e19c4d5-2b86-4fa3-a0d7-c35b68e1f924"]
struct Roster(Vec<RosterEntry>);

impl NetMessage for Roster {}

impl Roster {
    /// The lowest place no player has.
    fn free_slot(&self) -> u32 {
        (0..)
            .find(|slot| self.0.iter().all(|entry| entry.slot != *slot))
            .unwrap_or_default()
    }

    fn entry(&self, player: u64) -> Option<RosterEntry> {
        self.0.iter().copied().find(|entry| entry.player == player)
    }
}

/// The session the command line asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Launch {
    Host(SocketAddr),
    Join(SocketAddr),
}

impl Launch {
    /// Reads `--host [address]` or `--join <address>`. Anything else on the
    /// command line is not the session's.
    fn from_args(args: impl IntoIterator<Item = String>) -> Result<Option<Self>, String> {
        let mut args = args.into_iter().peekable();
        while let Some(arg) = args.next() {
            let address = args.next_if(|value| !value.starts_with("--"));
            let parse = |address: &str| {
                address
                    .parse::<SocketAddr>()
                    .map_err(|_| format!("{arg} needs an address such as 127.0.0.1:7777"))
            };
            match arg.as_str() {
                "--host" => {
                    let address = address.as_deref().unwrap_or(DEFAULT_HOST_ADDRESS);
                    return parse(address).map(|address| Some(Self::Host(address)));
                }
                "--join" => {
                    let address = address.unwrap_or_default();
                    return parse(&address).map(|address| Some(Self::Join(address)));
                }
                _ => {}
            }
        }
        Ok(None)
    }

    fn start(self, network: &mut Network) {
        // Not where, as the address may be a friend's home.
        let (started, what) = match self {
            Self::Host(address) => (network.host(address), "host"),
            Self::Join(address) => (network.connect(address), "join"),
        };
        match started {
            Ok(()) => log::info!("Starting to {what} a session"),
            Err(error) => log::error!("Failed to {what} a session: {error}"),
        }
    }
}

impl ComponentUpdate for ComponentTankSession {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, registries, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let Some(mut session) = this.read(scene, Clone::clone) else {
            return;
        };
        let network = &mut resources.network;
        if !session.launched {
            session.launched = true;
            match Launch::from_args(std::env::args().skip(1)) {
                Ok(Some(launch)) => launch.start(network),
                Ok(None) => {}
                Err(error) => log::error!("{error}"),
            }
        }
        let previous = session.roster.clone();
        let left_host = session.follow(scene, network);
        if session.roster != previous {
            session.apply_roster(scene, registries, network.local_id());
        }
        if left_host {
            return_to_menu(scene);
        }
        receive_messages(scene, network);
        let dt = resources.time.delta_time();
        let host = network.local_id().filter(|_| network.is_host());
        let _ = this.write(scene, |component| match host {
            Some(_) => component.outbox.host = host,
            None => component.outbox = CombatOutbox::default(),
        });
        if host.is_some() {
            drive_remote_players(scene, network, dt);
            let events = this
                .write(scene, |component| {
                    std::mem::take(&mut component.outbox.events)
                })
                .unwrap_or_default();
            if !events.is_empty() {
                network.send(CombatEvents {
                    time: resources.time.time(),
                    events,
                });
            }
            session.since_snapshot += dt;
            if session.since_snapshot >= SNAPSHOT_PERIOD {
                session.since_snapshot %= SNAPSHOT_PERIOD;
                let tanks = player_tanks(scene, network.local_id());
                network.send(MatchSnapshot::of(scene, resources.time.time(), &tanks));
            }
        } else {
            session.show_match(scene, network, dt);
        }
        let _ = this.write(scene, |component| {
            session.outbox = std::mem::take(&mut component.outbox);
            *component = session;
        });
    }
}

impl ComponentTankSession {
    /// Brings the roster up to date with the session, sending it to every
    /// peer when hosting. Returns whether this client lost or left its host.
    fn follow(&mut self, scene: &Scene, network: &mut Network) -> bool {
        let events = network.take_events();
        let lost = events
            .iter()
            .any(|event| matches!(event, NetEvent::Disconnected { .. }));
        if lost {
            log::warn!("The session is over: the host left or did not answer");
        }
        // A client goes back to the menu by leaving: the match is the host's.
        if lost || (self.following.is_some() && menu_requested(scene)) {
            network.leave();
            self.roster = Roster::default();
            return true;
        }
        if let Some(host) = network.local_id().filter(|_| network.is_host()) {
            let previous = self.roster.clone();
            let mut players = vec![host];
            players.extend(network.peers());
            self.admit(scene, &players);
            // A late joiner gets the players who came before it this way too.
            if self.roster != previous {
                network.send(self.roster.clone());
            }
        } else if let Some(roster) = receive_from_host::<Roster>(network).pop() {
            self.roster = roster;
        }
        false
    }

    /// Takes in what the host sent of its match, and shows its phase, clock
    /// and result. Each tank takes its own state in its update, before the
    /// camera follows it: see [`show_host_tank`].
    fn show_match(&mut self, scene: &mut Scene, network: &mut Network, dt: f32) {
        self.following = network.local_id();
        if self.following.is_none() {
            self.history = SnapshotHistory::default();
            self.prediction = Prediction::default();
            self.upcoming.clear();
            return;
        }
        let mut arrived = false;
        for snapshot in receive_from_host::<MatchSnapshot>(network) {
            arrived |= self.history.add(snapshot);
        }
        self.history.advance(dt);
        if let Some(newest) = self.history.newest().filter(|_| arrived) {
            newest.show_match(scene, &player_tanks(scene, self.following));
        }
        self.upcoming
            .extend(receive_from_host::<CombatEvents>(network));
        self.play_events(scene);
    }

    /// Shows the targets, shots, hits and kills up to the time shown.
    fn play_events(&mut self, scene: &mut Scene) {
        let Some((shown, snapshot)) = self.history.shown() else {
            return;
        };
        let players = player_tanks(scene, self.following);
        let own = self.following.map(SharedObject::Tank);
        while let Some(due) = self.upcoming.pop_front_if(|events| events.time <= shown) {
            for event in due.events {
                if let CombatEvent::Fired {
                    round,
                    shooter,
                    input,
                    ..
                } = event
                {
                    let predicted = (shooter == own)
                        .then(|| self.prediction.confirm_shot(input))
                        .flatten();
                    if let Some(predicted) = predicted {
                        confirm_round(scene, predicted, round);
                        continue;
                    }
                }
                event.play(scene, &players);
            }
        }
        snapshot.show_targets(scene, &players);
    }

    /// Drops the players of the roster that are not in `players`, and adds
    /// the first one missing from it at a free spawn point. A player waits
    /// while their side has none.
    ///
    /// A point stays with its player until they leave, also once their tank
    /// has driven off it: a client that joins shows the tank there until the
    /// host's first snapshot arrives.
    fn admit(&mut self, scene: &Scene, players: &[u64]) {
        self.roster
            .0
            .retain(|entry| players.contains(&entry.player));
        let Some(&player) = players
            .iter()
            .find(|player| self.roster.entry(**player).is_none())
        else {
            return;
        };
        let slot = self.roster.free_slot();
        // The host's own tank is the only one there before it joins.
        let own_tank = (player == players[0]).then(|| local_tank(scene)).flatten();
        let taken: Vec<_> = self.roster.0.iter().map(|entry| entry.spawn).collect();
        if let Some(point) = free_spawn_point(scene, team_of(slot), own_tank, &taken) {
            self.roster.0.push(RosterEntry {
                player,
                slot,
                spawn: scene.uuid(point),
            });
        }
    }

    /// Gives every player of the roster a tank and removes the tanks of
    /// those no longer in it. `local` is this peer's player.
    fn apply_roster(&self, scene: &mut Scene, registries: &Registries, local: Option<u64>) {
        let own = local.and_then(|player| self.roster.entry(player));
        if let Some(tank) = local_tank(scene) {
            self.paint(scene, tank, own.map_or(0, |entry| entry.slot));
            let team =
                scene.read_component::<ComponentRespawnState, _, _>(tank, |state| state.team);
            match own {
                Some(entry) if team != Some(entry.team()) => {
                    join_team(scene, tank, entry.team(), entry.spawn);
                }
                Some(_) => {}
                None => {
                    let _ = scene.write_component::<ComponentRespawnState, _>(tank, |state| {
                        state.team = SPAWN_TEAM_ANY;
                    });
                }
            }
        }
        let remote: Vec<_> = scene
            .query::<ComponentRemoteTank>()
            .map(|(tank, remote)| (tank, remote.player))
            .collect();
        for &(tank, player) in &remote {
            if self.roster.entry(player).is_none() {
                scene.delete(rig(scene, tank));
            }
        }
        for entry in &self.roster.0 {
            let known = remote.iter().any(|(_, player)| *player == entry.player);
            if !known && Some(entry.player) != local {
                self.spawn_remote_tank(scene, registries, entry);
            }
        }
    }

    fn spawn_remote_tank(&self, scene: &mut Scene, registries: &Registries, entry: &RosterEntry) {
        let Some(prefab) = self.tank.get_ref(registries) else {
            log::error!("The session has no tank prefab for player {}", entry.player);
            return;
        };
        let root = match scene.instantiate_prefab(&prefab.read(), None) {
            Ok(root) => root,
            Err(error) => {
                log::error!("Failed to spawn a player's tank: {error}");
                return;
            }
        };
        let Some(tank) = scene
            .descendants_with::<ComponentTankController>(root)
            .next()
        else {
            log::error!("The session's tank prefab holds no tank");
            scene.delete(root);
            return;
        };
        let parts = scene.write_component::<ComponentTankController, _>(tank, |controller| {
            [
                std::mem::take(&mut controller.camera),
                std::mem::take(&mut controller.crosshair),
            ]
        });
        for part in parts.into_iter().flatten() {
            if let Some(object) = part.game_object(scene) {
                // It is deleted next frame, and must not become this
                // frame's view until then.
                scene.set_component_enabled::<ComponentCamera>(object, false);
                scene.delete(object);
            }
        }
        scene.add_component(
            tank,
            ComponentRemoteTank {
                player: entry.player,
                ..Default::default()
            },
        );
        // The scene has started, so nothing else gives this tank its score.
        scene.add_component(tank, ComponentCombatStats::default());
        let _ = scene.write_component::<ComponentID, _>(tank, |id| {
            id.name = format!("Player {}", entry.slot + 1);
        });
        self.paint(scene, tank, entry.slot);
        join_team(scene, tank, entry.team(), entry.spawn);
    }

    /// Gives the coloured parts of `tank` the colour of `slot`.
    fn paint(&self, scene: &mut Scene, tank: GameObject, slot: u32) {
        if self.colors.is_empty() {
            return;
        }
        let color = &self.colors[slot as usize % self.colors.len()];
        let parts: Vec<_> = scene.descendants_with::<ComponentMesh>(tank).collect();
        for part in parts {
            let colored = scene
                .read_component::<ComponentMesh, _, _>(part, |mesh| {
                    mesh.material != *color && self.colors.contains(&mesh.material)
                })
                .unwrap_or(false);
            if colored {
                let _ = scene.write_component::<ComponentMesh, _>(part, |mesh| {
                    mesh.material = color.clone();
                });
            }
        }
    }
}

/// The tank with the HUD, which this peer's player drives.
fn local_tank(scene: &Scene) -> Option<GameObject> {
    scene.objects_with::<ComponentTankHud>().next()
}

/// Every player's tank in this scene. `local` is this peer's player.
pub(crate) fn player_tanks(scene: &Scene, local: Option<u64>) -> Vec<(u64, GameObject)> {
    let own = local.zip(local_tank(scene));
    let remote = scene
        .query::<ComponentRemoteTank>()
        .map(|(tank, remote)| (remote.player, tank));
    own.into_iter().chain(remote).collect()
}

/// Whether this peer is a client, whose match the host simulates.
pub(crate) fn follows_host(scene: &Scene) -> bool {
    scene
        .query::<ComponentTankSession>()
        .any(|(_, session)| session.following.is_some())
}

/// On a client, brings another player's `tank` to where it is shown now.
pub(crate) fn show_host_tank(scene: &mut Scene, tank: GameObject) {
    let Some(player) =
        scene.read_component::<ComponentRemoteTank, _, _>(tank, |remote| remote.player)
    else {
        return;
    };
    let shown = scene
        .query::<ComponentTankSession>()
        .find_map(|(_, session)| session.history.tank(player));
    if let Some(shown) = shown {
        shown.drive.show(scene, tank);
        shown.show_condition(scene, tank);
    }
}

/// On a client, brings the local player's `tank` in line with the host's
/// newest word on it. Returns the inputs to simulate again, which are none
/// unless the host drove it elsewhere than this peer predicted. `None` while
/// the host has no tank for this player.
pub(crate) fn correct_own_tank(scene: &mut Scene, tank: GameObject) -> Option<Vec<TankInput>> {
    let object = scene.objects_with::<ComponentTankSession>().next()?;
    let (host, replay) = scene
        .write_component::<ComponentTankSession, _>(object, |session| {
            let player = session.following?;
            let host = *session.history.newest()?.tank(player)?;
            let replay = session.prediction.confirm(host.last_input, &host.drive);
            Some((host, replay))
        })
        .flatten()?;
    host.show_condition(scene, tank);
    if replay.is_some() {
        host.drive.show(scene, tank);
    }
    Some(replay.unwrap_or_default())
}

/// On a client, remembers what `input` did to the local player's `tank`.
pub(crate) fn remember_prediction(scene: &mut Scene, tank: GameObject, input: TankInput) {
    let object = scene.objects_with::<ComponentTankSession>().next();
    if let Some((object, after)) = object.zip(TankDrive::of(scene, tank)) {
        let _ = scene.write_component::<ComponentTankSession, _>(object, |session| {
            session.prediction.predicted(input, after);
        });
    }
}

/// On a client, remembers that the shot of the input `number` was shown.
pub(crate) fn remember_shot(scene: &mut Scene, number: u32) {
    let session = scene.objects_with::<ComponentTankSession>().next();
    if let Some(object) = session {
        let _ = scene.write_component::<ComponentTankSession, _>(object, |session| {
            session.prediction.shot(number);
        });
    }
}

/// Gives the local player's round that `input` fired the host's number for
/// it. The round may have hit something here already.
fn confirm_round(scene: &mut Scene, input: u32, round: u32) {
    let object = scene
        .query::<ComponentProjectile>()
        .find(|(_, projectile)| projectile.round == 0 && projectile.input == input)
        .map(|(object, _)| object);
    if let Some(object) = object {
        let _ = scene.write_component::<ComponentProjectile, _>(object, |projectile| {
            projectile.round = round;
        });
    }
}

/// The session of a host, and what each object is called on every peer.
fn hosted(scene: &Scene) -> Option<(GameObject, impl Fn(GameObject) -> SharedObject + '_)> {
    let (session, host) = scene
        .query::<ComponentTankSession>()
        .find_map(|(object, session)| Some((object, session.outbox.host?)))?;
    let own = local_tank(scene);
    let name = move |object| {
        let player = if Some(object) == own {
            Some(host)
        } else {
            scene.read_component::<ComponentRemoteTank, _, _>(object, |remote| remote.player)
        };
        player.map_or_else(
            || SharedObject::Scene(scene.uuid(object)),
            SharedObject::Tank,
        )
    };
    Some((session, name))
}

/// On a host, tells the clients of an event. `event` gets what each object is
/// called on every peer. Does nothing elsewhere.
pub(crate) fn tell_clients(
    scene: &mut Scene,
    event: impl FnOnce(&dyn Fn(GameObject) -> SharedObject) -> CombatEvent,
) {
    let Some((session, event)) = hosted(scene).map(|(session, name)| (session, event(&name)))
    else {
        return;
    };
    let _ = scene.write_component::<ComponentTankSession, _>(session, |session| {
        session.outbox.events.push(event);
    });
}

/// On a host, tells the clients of a fired round and returns its number.
pub(crate) fn tell_clients_of_round(
    scene: &mut Scene,
    projectile: &ComponentProjectile,
    position: Vec3,
    rotation: UnitQuaternion<f32>,
) -> Option<u32> {
    let (session, shooter) = hosted(scene).map(|(session, name)| {
        let shooter = projectile.shooter.game_object(scene).map(name);
        (session, shooter)
    })?;
    scene.write_component::<ComponentTankSession, _>(session, |session| {
        session
            .outbox
            .fired(projectile, shooter, position, rotation)
    })
}

/// The topmost object of the prefab instance `tank` is part of.
fn rig(scene: &Scene, tank: GameObject) -> GameObject {
    scene
        .ancestors(tank)
        .filter(|parent| *parent != scene.root())
        .last()
        .unwrap_or(tank)
}

/// Whether the local player asked for the main menu.
fn menu_requested(scene: &Scene) -> bool {
    scene
        .query::<ComponentGameState>()
        .any(|(_, state)| state.return_to_menu_requested)
}

fn return_to_menu(scene: &mut Scene) {
    let Some(state) = scene.objects_with::<ComponentGameState>().next() else {
        return;
    };
    let _ = scene.write_component::<ComponentGameState, _>(state, |state| {
        state.return_to_menu_requested = true;
    });
}

#[cfg(test)]
mod tests;
