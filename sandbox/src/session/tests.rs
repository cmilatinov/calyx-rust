use super::{ComponentRemoteTank, ComponentTankSession, Launch, Roster};
use crate::combat::{ComponentCombatStats, ComponentKillFeed};
use crate::combat_events::{CombatEvent, CombatEvents};
use crate::combat_sounds::tests::{game_sounds, CANNON, DESTROYED, TARGET_HIT};
use crate::game_state::{ComponentGameState, GamePhase};
use crate::health::ComponentHealth;
use crate::hud::ComponentTankHud;
use crate::match_rules::{
    ComponentMatchRules, MatchEnd, MatchOutcome, MatchWinner, MATCH_MODE_FREE_FOR_ALL,
};
use crate::match_snapshot::MatchSnapshot;
use crate::projectile::{apply_projectile_damage, ComponentProjectile, ComponentProjectileTarget};
use crate::sandbox_message::{NetCombatant, SandboxMessage};
use crate::sentry::ComponentSentry;
use crate::spawn::{ComponentRespawnState, ComponentSpawnPoint, SPAWN_TEAM_ANY};
use crate::tank::ComponentTankController;
use calyx_engine::assets::{audio_clip::AudioClip, AssetRef};
use calyx_engine::component::{ComponentCamera, ComponentID, ComponentMesh, ComponentTransform};
use calyx_engine::math::Transform;
use calyx_engine::net::{ComponentNetworkObject, Relay};
use calyx_engine::registries::Registries;
use calyx_engine::scene::{GameObject, Prefab, Scene};
use calyx_engine::test_support::{HeadlessSceneRunner, TestAssets};
use calyx_engine::utils::Uuid;
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec3, Vec3};
use std::collections::HashSet;
use std::time::{Duration, Instant};

const TANK_PREFAB: Uuid = Uuid::from_u128(0x3320b997_505d_3203_7529_7e9dca148584);
const COLORS: [Uuid; 2] = [
    Uuid::from_u128(0x35e0c5c9_c703_563c_9a17_c6ad1b0e9482),
    Uuid::from_u128(0x2673a55e_8bfa_549c_927e_e2567307ff26),
];

/// A scene with the local player's tank, a session and two spawn points a
/// side.
fn session_scene(registries: &Registries) -> Scene {
    let mut scene = registries.scene();
    let prefab = registries.assets().load_by_id::<Prefab>(TANK_PREFAB);
    let root = scene
        .instantiate_prefab(&prefab.unwrap().read(), None)
        .unwrap();
    let tank = scene
        .descendants_with::<ComponentTankController>(root)
        .next()
        .unwrap();
    scene.add_component(tank, ComponentTankHud::default());
    for (index, team) in [SPAWN_TEAM_ANY, 1, SPAWN_TEAM_ANY, 1]
        .into_iter()
        .enumerate()
    {
        let point = scene.create(None, None);
        scene.add_component(
            point,
            ComponentSpawnPoint {
                team,
                order: index as u32,
                ..Default::default()
            },
        );
        let at = Transform::from_xyz(index as f32 * 10.0, 0.0, 0.0);
        scene.set_world_transform(point, at.matrix());
    }
    let target = scene.create(None, None);
    scene.add_component(target, ComponentProjectileTarget::default());
    scene.add_component(
        target,
        ComponentHealth {
            destroy_on_death: true,
            ..Default::default()
        },
    );
    let at = Transform::from_xyz(-500.0, 0.0, 0.0);
    scene.set_world_transform(target, at.matrix());
    let session = scene.create(None, None);
    scene.add_component(
        session,
        ComponentTankSession {
            tank: AssetRef::from_id(TANK_PREFAB),
            colors: COLORS.map(AssetRef::from_id).to_vec(),
            ..Default::default()
        },
    );
    scene.add_component(
        session,
        ComponentGameState {
            phase: GamePhase::Playing.as_u32(),
            ..Default::default()
        },
    );
    scene
}

/// Peers in one process over loopback, the host first.
struct Session {
    peers: Vec<HeadlessSceneRunner>,
    registries: Registries,
    /// What every peer loads: the ids of its objects are the same for all.
    scene: Scene,
    _assets: TestAssets,
}

impl Session {
    fn new() -> Self {
        let assets = TestAssets::sandbox();
        let registries = assets.registries();
        registries.reload_types(|types| crate::plugin_main(types));
        let scene = session_scene(&registries);
        let mut host = HeadlessSceneRunner::from_scene(scene.clone());
        host.resources_mut()
            .network
            .host("127.0.0.1:0".parse().unwrap())
            .unwrap();
        Self {
            peers: vec![host],
            registries,
            scene,
            _assets: assets,
        }
    }

    fn join(&mut self) {
        let address = self.peers[0].resources().network.host_addr().unwrap();
        let mut peer = HeadlessSceneRunner::from_scene(self.scene.clone());
        peer.resources_mut().network.connect(address).unwrap();
        self.peers.push(peer);
    }

    fn step(&mut self) {
        let registries = self.registries.clone();
        for peer in &mut self.peers {
            peer.step();
            // The player's frame: the network by the frame's time, then the
            // scene's share of its messages.
            let mut network = std::mem::take(&mut peer.resources_mut().network);
            network.update(&mut peer.resources_mut().time);
            network.update_scene(peer.scene_mut(), &registries);
            peer.resources_mut().network = network;
        }
    }

    /// Steps every peer until `done` holds, and one frame more for objects
    /// deleted meanwhile to go.
    fn step_until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        while !done(self) {
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "timed out: {what}"
            );
            self.step();
            std::thread::sleep(Duration::from_millis(1));
        }
        self.step();
    }

    fn tank_counts(&self) -> Vec<usize> {
        self.peers
            .iter()
            .map(|peer| crate::vision::tank_combatants(peer.scene()).count())
            .collect()
    }
}

fn own_tank(scene: &Scene) -> GameObject {
    scene.objects_with::<ComponentTankHud>().next().unwrap()
}

/// Each tank's place and index into [`COLORS`], by the player who drives it.
fn tanks(peer: &HeadlessSceneRunner) -> Vec<(u64, [i32; 3], usize)> {
    let scene = peer.scene();
    let local = peer.resources().network.local_id().unwrap();
    let mut tanks: Vec<_> = crate::vision::tank_combatants(scene)
        .map(|tank| {
            let player = scene
                .read_component::<ComponentRemoteTank, _, _>(tank, |remote| remote.player)
                .unwrap_or(local);
            let color = scene
                .descendants_with::<ComponentMesh>(tank)
                .find_map(|part| {
                    scene
                        .read_component::<ComponentMesh, _, _>(part, |mesh| {
                            COLORS
                                .iter()
                                .position(|color| mesh.material == AssetRef::from_id(*color))
                        })
                        .flatten()
                })
                .unwrap();
            let at = scene.world_transform(tank).position;
            (player, [at.x, at.y, at.z].map(|v| v.round() as i32), color)
        })
        .collect();
    tanks.sort();
    tanks
}

#[test]
fn every_peer_shows_a_tank_for_each_player_a_late_joiner_included() {
    let mut session = Session::new();
    session.join();
    session.step_until("the first client", |s| s.tank_counts() == [2, 2]);
    session.join();
    session.step_until("the late joiner", |s| s.tank_counts() == [3, 3, 3]);

    let host = tanks(&session.peers[0]);
    let mut places: Vec<_> = host.iter().map(|(_, place, _)| *place).collect();
    places.sort();
    assert_eq!(places, [[0, 0, 0], [10, 0, 0], [20, 0, 0]]);
    for peer in &session.peers {
        assert_eq!(tanks(peer), host, "every peer agrees on who is where");
        let scene = peer.scene();
        let (camera, _) = scene.main_camera().unwrap();
        let own = scene
            .read_component::<ComponentTankController, _, _>(own_tank(scene), |tank| {
                tank.camera.game_object(scene)
            })
            .unwrap();
        assert_eq!(own, Some(camera), "the view follows the peer's own tank");
        assert_eq!(scene.objects_with::<ComponentCamera>().count(), 1);
        assert!(
            crate::vision::tank_combatants(scene)
                .all(|tank| scene.has::<ComponentCombatStats>(tank)),
            "every tank can score"
        );
    }
}

#[test]
fn a_leaving_player_takes_their_tank_with_them() {
    let mut session = Session::new();
    session.join();
    session.join();
    session.step_until("both clients", |s| s.tank_counts() == [3, 3, 3]);
    session.peers.remove(1);
    session.step_until("the leaver's tank", |s| s.tank_counts() == [2, 2]);
    assert_eq!(tanks(&session.peers[0]), tanks(&session.peers[1]));
}

#[test]
fn a_client_whose_host_left_is_alone_on_the_main_menu() {
    let mut session = Session::new();
    session.join();
    session.step_until("the client", |s| s.tank_counts() == [2, 2]);
    session.peers.remove(0);
    session.step_until("the menu", |s| {
        crate::game_state::game_phase(s.peers[0].scene()) == Some(GamePhase::MainMenu)
    });
    assert_eq!(session.tank_counts(), [1]);
    let scene = session.peers[0].scene();
    let team =
        scene.read_component::<ComponentRespawnState, _, _>(own_tank(scene), |state| state.team);
    assert_eq!(team, Some(SPAWN_TEAM_ANY));
}

#[test]
fn a_joining_player_never_starts_on_another_tank() {
    let mut session = Session::new();
    session.step_until("the host's tank", |s| tanks(&s.peers[0])[0].1 == [0, 0, 0]);
    // The host drives onto the point the first joiner would get.
    let scene = session.peers[0].scene_mut();
    let own = own_tank(scene);
    let moved = Transform::from_xyz(10.0, 0.0, 0.5);
    scene.set_world_transform(own, moved.matrix());
    session.join();
    session.step_until("the client", |s| s.tank_counts() == [2, 2]);
    let scene = session.peers[1].scene();
    let start = scene.world_transform(own_tank(scene)).position;
    assert!(
        (start.x - 30.0).abs() < 0.1,
        "the side's other point: {start:?}"
    );
}

#[test]
fn a_joining_player_never_starts_where_another_player_started() {
    let mut session = Session::new();
    session.join();
    session.step_until("the first client", |s| s.tank_counts() == [2, 2]);
    // The host's point is clear on the host, but not on the clients.
    let scene = session.peers[0].scene_mut();
    let own = own_tank(scene);
    let moved = Transform::from_xyz(60.0, 0.0, 0.0);
    scene.set_world_transform(own, moved.matrix());
    session.join();
    session.step_until("the host's teammate", |s| s.tank_counts() == [3, 3, 3]);
    for client in &session.peers[1..] {
        let mut places: Vec<_> = tanks(client).iter().map(|tank| tank.1).collect();
        places.sort();
        places.dedup();
        assert_eq!(places.len(), 3, "each tank has its own place: {places:?}");
    }
}

/// The tank on `peer` of the player at `of`.
fn tank_of(session: &Session, peer: usize, of: usize) -> GameObject {
    let player = session.peers[of].resources().network.local_id();
    let scene = session.peers[peer].scene();
    super::player_tanks(scene, session.peers[peer].resources().network.local_id())
        .into_iter()
        .find(|(id, _)| Some(*id) == player)
        .unwrap()
        .1
}

fn place(session: &Session, peer: usize, tank: GameObject) -> Vec3 {
    session.peers[peer].scene().world_transform(tank).position
}

fn controller(session: &Session, peer: usize, tank: GameObject) -> ComponentTankController {
    let scene = session.peers[peer].scene();
    scene
        .read_component::<ComponentTankController, _, _>(tank, |tank| *tank)
        .unwrap()
}

fn steps(session: &mut Session, count: usize) {
    for _ in 0..count {
        session.step();
    }
}

#[test]
fn a_clients_tank_moves_on_the_host_by_its_inputs_alone() {
    let mut session = Session::new();
    session.join();
    session.step_until("the client", |s| s.tank_counts() == [2, 2]);
    let tank = tank_of(&session, 0, 1);
    let host_tank = tank_of(&session, 0, 0);
    let own = tank_of(&session, 1, 1);
    let start = place(&session, 0, tank);
    let host_start = place(&session, 0, host_tank);

    // The host does not take the client's word for where its tank is, and the
    // client takes the host's.
    let away = Transform::from_xyz(200.0, 0.0, 0.0);
    let scene = session.peers[1].scene_mut();
    scene.set_world_transform(own, away.matrix());
    steps(&mut session, 20);
    assert_eq!(place(&session, 0, tank), start);
    assert!((place(&session, 1, own) - start).magnitude() < 1e-3);

    session.peers[1].press_key(egui::Key::W);
    steps(&mut session, 60);
    session.peers[1].release_key(egui::Key::W);
    steps(&mut session, 60);
    let driven = place(&session, 0, tank) - start;
    assert!(driven.magnitude() > 3.0, "it drove: {driven:?}");
    assert!((place(&session, 1, own) - place(&session, 0, tank)).magnitude() < 1e-3);
    assert_eq!(
        place(&session, 0, host_tank),
        host_start,
        "a client drives no tank but its own"
    );
    let sent = controller(&session, 1, own).inputs_sent;
    let done = session.peers[0]
        .scene()
        .read_component::<ComponentRemoteTank, _, _>(tank, |remote| remote.last_input)
        .unwrap();
    assert!(
        done > 0 && done <= sent && sent - done < 10,
        "{done} of {sent}"
    );
}

#[test]
fn a_client_drives_its_own_tank_at_once_and_ends_up_where_the_host_does() {
    let mut session = Session::new();
    session.join();
    session.step_until("the client", |s| s.tank_counts() == [2, 2]);
    steps(&mut session, 30);
    let tank = tank_of(&session, 0, 1);
    let own = tank_of(&session, 1, 1);

    // The key moves the tank in the same frame. After it, the tank only ever
    // goes on: a correction would set it back or ahead.
    session.peers[1].press_key(egui::Key::W);
    session.peers[1].press_key(egui::Key::Space);
    let mut last = place(&session, 1, own);
    let mut speed = 0.0;
    let mut seen: [HashSet<Uuid>; 2] = Default::default();
    for frame in 0..90 {
        step_seeing(&mut session, &mut seen, 1);
        let now = place(&session, 1, own);
        let moved = (now - last).magnitude();
        assert!(moved > 0.0, "frame {frame}");
        assert!(
            moved - speed < 0.02 && speed - moved < 0.02,
            "frame {frame}"
        );
        (last, speed) = (now, moved);
    }

    // The two are made to disagree while the client drives on.
    let scene = session.peers[1].scene_mut();
    let wrong = place_near(scene, own, vec3(1.5, 0.0, 0.0));
    scene.set_world_transform(own, wrong.matrix());
    step_seeing(&mut session, &mut seen, 60);
    session.peers[1].release_key(egui::Key::W);
    session.peers[1].release_key(egui::Key::Space);
    step_seeing(&mut session, &mut seen, 60);
    let off = (place(&session, 1, own) - place(&session, 0, tank)).magnitude();
    assert!(off < 0.01, "{off}");
    let (here, host) = (controller(&session, 1, own), controller(&session, 0, tank));
    assert_eq!(here.ammo, host.ammo);
    // Simulating the inputs again showed no shot twice.
    let [on_host, here] = seen.map(|rounds| rounds.len());
    assert!(on_host > 1);
    assert_eq!(here, on_host);
}

/// Steps `count` times, adding the rounds in flight on each peer to `seen`.
fn step_seeing<const PEERS: usize>(
    session: &mut Session,
    seen: &mut [HashSet<Uuid>; PEERS],
    count: usize,
) {
    for _ in 0..count {
        session.step();
        for (peer, seen) in seen.iter_mut().enumerate() {
            seen.extend(rounds(session, peer));
        }
    }
}

#[test]
fn a_client_without_a_place_waits_with_a_still_tank() {
    let mut session = Session::new();
    // Only the host's own point is left.
    let scene = session.peers[0].scene_mut();
    let points: Vec<_> = scene.objects_with::<ComponentSpawnPoint>().collect();
    for point in points {
        let _ = scene.write_component::<ComponentSpawnPoint, _>(point, |spawn| {
            spawn.active = spawn.order == 0;
        });
    }
    session.join();
    session.step_until("the client to follow", |s| {
        crate::session::follows_host(s.peers[1].scene())
    });
    let own = own_tank(session.peers[1].scene());
    let start = place(&session, 1, own);
    session.peers[1].press_key(egui::Key::W);
    steps(&mut session, 60);
    assert_eq!(place(&session, 1, own), start);
    assert_eq!(controller(&session, 1, own).inputs_sent, 0);

    let scene = session.peers[0].scene_mut();
    let points: Vec<_> = scene.objects_with::<ComponentSpawnPoint>().collect();
    for point in points {
        let _ = scene.write_component::<ComponentSpawnPoint, _>(point, |spawn| {
            spawn.active = true;
        });
    }
    session.step_until("a place", |s| {
        s.tank_counts() == [2, 2] && controller(s, 1, own).inputs_sent > 10
    });
}

fn place_near(scene: &Scene, tank: GameObject, offset: Vec3) -> Transform {
    let mut transform = scene.world_transform(tank);
    transform.position += offset;
    transform
}

#[test]
fn the_hosts_ammo_and_reload_decide_a_clients_shots() {
    let mut session = Session::new();
    session.join();
    session.step_until("the client", |s| s.tank_counts() == [2, 2]);
    let tank = tank_of(&session, 0, 1);
    let own = tank_of(&session, 1, 1);
    let set_ammo = |peer: &mut HeadlessSceneRunner, tank, ammo| {
        let _ = peer
            .scene_mut()
            .write_component::<ComponentTankController, _>(tank, |tank| {
                tank.ammo = ammo;
                tank.reload_remaining = tank.reload_duration;
            });
    };
    // The client claims plenty of ammo, while on the host it is reloading.
    set_ammo(&mut session.peers[1], own, 6);
    set_ammo(&mut session.peers[0], tank, 0);
    session.peers[1].press_key(egui::Key::Space);
    steps(&mut session, 30);
    let rounds = |session: &Session| {
        let scene = session.peers[0].scene();
        scene.objects_with::<ComponentProjectile>().count()
    };
    assert_eq!(
        (rounds(&session), controller(&session, 0, tank).ammo),
        (0, 0)
    );

    session.step_until("the reload and a shot", |s| rounds(s) == 1);
    let loaded = controller(&session, 0, tank);
    assert_eq!(loaded.ammo + 1, loaded.max_ammo);
}

/// The ids of the rounds in flight on `peer`.
fn rounds(session: &Session, peer: usize) -> Vec<Uuid> {
    let scene = session.peers[peer].scene();
    scene
        .objects_with::<ComponentProjectile>()
        .map(|round| scene.uuid(round))
        .collect()
}

fn named(session: &Session, peer: usize, name: &str) -> usize {
    let scene = session.peers[peer].scene();
    scene
        .objects()
        .filter(|object| scene.name(*object) == name)
        .count()
}

fn health(session: &Session, peer: usize, object: GameObject) -> f32 {
    let scene = session.peers[peer].scene();
    scene
        .read_component::<ComponentHealth, _, _>(object, |health| health.current_health)
        .unwrap()
}

#[test]
fn every_client_sees_the_hosts_round_its_hit_and_the_kill() {
    let mut session = Session::new();
    session.join();
    // The first to join is on the other side, so its end is a kill.
    session.step_until("the first client", |s| s.tank_counts() == [2, 2]);
    session.join();
    for peer in &mut session.peers {
        let feed = peer.scene_mut().create(None, None);
        peer.scene_mut()
            .add_component(feed, ComponentKillFeed::default());
        peer.scene_mut().add_component(feed, game_sounds());
    }
    for id in [CANNON, TARGET_HIT, DESTROYED[0]] {
        let clip = session.registries.assets();
        let clip = clip.load_by_id::<AudioClip>(id.parse().unwrap());
        assert!(clip.is_ok(), "{id}");
    }
    session.step_until("both clients", |s| s.tank_counts() == [3, 3, 3]);

    steps(&mut session, 40);
    session.peers[0].press_key(egui::Key::Space);
    session.step();
    session.peers[0].release_key(egui::Key::Space);

    // The first client's tank is in the way of the round, one hit from its end.
    let victim = tank_of(&session, 0, 1);
    let scene = session.peers[0].scene_mut();
    let (round, flight) = scene
        .query::<ComponentProjectile>()
        .next()
        .map(|(round, projectile)| (round, *projectile))
        .unwrap();
    let mut ahead = scene.world_transform(victim);
    ahead.position = scene.world_transform(round).position + flight.direction * 15.0;
    crate::spawn::place_at(scene, victim, &ahead);
    let _ = scene.write_component::<ComponentRespawnState, _>(victim, |state| {
        state.invulnerability_remaining = 0.0;
    });
    let _ = scene.write_component::<ComponentHealth, _>(victim, |health| {
        health.current_health = 1.0;
    });

    let feed = |session: &Session, peer: usize| {
        let scene = session.peers[peer].scene();
        let (_, feed) = scene.query::<ComponentKillFeed>().next().unwrap();
        feed.entries()
            .map(|entry| (entry.killer_id, entry.victim_id))
            .collect::<Vec<_>>()
    };
    let mut seen: [HashSet<Uuid>; 3] = Default::default();
    let mut flashes = [0; 3];
    let mut heard: [Vec<String>; 3] = Default::default();
    let mut listen = |session: &Session| {
        for (heard, peer) in heard.iter_mut().zip(&session.peers) {
            let started = peer.started_sounds().iter();
            let one_shots = started.filter(|sound| !sound.looped);
            heard.extend(one_shots.map(|sound| sound.clip.to_string()));
        }
    };
    // The host fired in the step before.
    listen(&session);
    let start = Instant::now();
    while (0..3).any(|peer| feed(&session, peer).is_empty()) {
        assert!(start.elapsed() < Duration::from_secs(60), "no kill");
        for peer in 0..3 {
            seen[peer].extend(rounds(&session, peer));
            flashes[peer] = flashes[peer].max(named(&session, peer, "Muzzle Flash"));
        }
        session.step();
        listen(&session);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(seen.map(|rounds| rounds.len()), [1, 1, 1]);
    assert_eq!(flashes, [1, 1, 1]);

    for _ in 0..30 {
        steps(&mut session, 1);
        listen(&session);
    }
    for (peer, heard) in heard.iter().enumerate() {
        assert_eq!(heard, &[CANNON, TARGET_HIT, DESTROYED[0]], "peer {peer}");
    }
    for peer in 0..3 {
        let events = feed(&session, peer);
        assert_eq!(events.len(), 1);
        let scene = session.peers[peer].scene();
        let (killer, victim) = (tank_of(&session, peer, 0), tank_of(&session, peer, 1));
        assert_eq!(
            events[0].0,
            Some(scene.uuid(killer)),
            "each peer's own tank for the player"
        );
        assert_eq!(events[0].1, scene.uuid(victim));
        let stats = |tank| {
            scene
                .read_component::<ComponentCombatStats, _, _>(tank, |s| (s.kills, s.deaths))
                .unwrap()
        };
        assert_eq!(
            (stats(killer), stats(victim)),
            ((1, 0), (0, 1)),
            "peer {peer}"
        );
        assert!(rounds(&session, peer).is_empty());
    }
}

#[test]
fn a_clients_own_shot_shows_at_once_and_only_once() {
    let mut session = Session::new();
    session.join();
    session.step_until("the client", |s| s.tank_counts() == [2, 2]);
    let on_host = tank_of(&session, 0, 1);
    let _ = session.peers[0]
        .scene_mut()
        .write_component::<ComponentRespawnState, _>(on_host, |state| {
            state.invulnerability_remaining = 0.0;
        });
    steps(&mut session, 40);
    assert!(rounds(&session, 1).is_empty());
    session.peers[1].press_key(egui::Key::Space);
    session.peers[1].step();
    assert_eq!(rounds(&session, 1).len(), 1, "before the host heard of it");
    session.peers[1].release_key(egui::Key::Space);

    let mut seen: [HashSet<Uuid>; 2] = Default::default();
    let mut confirmed = false;
    for _ in 0..60 {
        session.step();
        std::thread::sleep(Duration::from_millis(1));
        for (peer, seen) in seen.iter_mut().enumerate() {
            seen.extend(rounds(&session, peer));
        }
        let scene = session.peers[1].scene();
        confirmed |= scene
            .query::<ComponentProjectile>()
            .any(|(_, projectile)| projectile.round != 0);
    }
    assert_eq!(seen.map(|rounds| rounds.len()), [1, 1]);
    assert!(confirmed);
}

#[test]
fn a_shot_the_host_fires_an_input_later_shows_once() {
    let mut session = Session::new();
    session.join();
    session.step_until("the client", |s| s.tank_counts() == [2, 2]);
    steps(&mut session, 40);
    let mut seen: [HashSet<Uuid>; 2] = Default::default();
    session.peers[1].press_key(egui::Key::Space);
    while seen[0].is_empty() {
        step_seeing(&mut session, &mut seen, 1);
    }
    // The host's cooldown falls behind by less than a correction puts right.
    // The next shot is one input later there.
    let tank = tank_of(&session, 0, 1);
    let _ = session.peers[0]
        .scene_mut()
        .write_component::<ComponentTankController, _>(tank, |tank| {
            tank.fire_cooldown_remaining += 0.008;
        });
    step_seeing(&mut session, &mut seen, 30);
    session.peers[1].release_key(egui::Key::Space);
    step_seeing(&mut session, &mut seen, 60);
    assert_eq!(seen.map(|rounds| rounds.len()), [2, 2]);
}

#[test]
fn a_clients_round_hurts_nobody_on_the_client() {
    let mut session = Session::new();
    session.join();
    session.step_until("the client", |s| s.tank_counts() == [2, 2]);
    // Only the client has the host's tank in front of its gun.
    let own = tank_of(&session, 1, 1);
    let target = session.peers[1]
        .scene()
        .objects_with::<ComponentProjectileTarget>()
        .find(|target| {
            !session.peers[1]
                .scene()
                .has::<ComponentTankController>(*target)
        })
        .unwrap();
    let scene = session.peers[1].scene_mut();
    let mut ahead = scene.world_transform(own);
    ahead.position += ahead.forward() * 8.0;
    scene.set_world_transform(target, ahead.matrix());
    steps(&mut session, 40);
    let full = health(&session, 1, target);
    session.peers[1].press_key(egui::Key::Space);
    session.peers[1].step();
    session.peers[1].release_key(egui::Key::Space);
    assert_eq!(rounds(&session, 1).len(), 1);
    let start = place(&session, 1, own);
    session.step_until("the round to end", |s| rounds(s, 1).is_empty());
    assert_eq!(health(&session, 1, target), full);
    assert_eq!(place(&session, 1, own), start);
}

#[test]
fn every_client_has_the_hosts_targets() {
    let mut session = Session::new();
    let [destroyed, damaged, sentry] = [1, 2, 3].map(Uuid::from_u128);
    let add_targets = |scene: &mut Scene| {
        for id in [destroyed, damaged, sentry] {
            let target = scene.create(
                Some(ComponentID {
                    id,
                    ..Default::default()
                }),
                None,
            );
            scene.add_component(target, ComponentProjectileTarget::default());
            scene.add_component(
                target,
                ComponentHealth {
                    destroy_on_death: true,
                    ..Default::default()
                },
            );
            if id == sentry {
                scene.add_component(target, ComponentSentry::default());
            }
        }
    };
    add_targets(&mut session.scene);
    add_targets(session.peers[0].scene_mut());
    session.join();
    session.step_until("the client", |s| s.tank_counts() == [2, 2]);

    let targets = |session: &Session, peer: usize| {
        let scene = session.peers[peer].scene();
        [destroyed, damaged, sentry]
            .map(|id| scene.find(id).map(|target| health(session, peer, target)))
    };
    assert_eq!(targets(&session, 1), [Some(100.0); 3]);
    let shooter = tank_of(&session, 0, 0);
    for (id, damage) in [(destroyed, 100.0), (damaged, 40.0), (sentry, 100.0)] {
        let target = session.peers[0].scene().find(id).unwrap();
        hit(&mut session, 0, shooter, target, damage);
    }
    let expected = [None, Some(60.0), None];
    session.step_until("the hits", |s| targets(s, 1) == expected);

    // A client that joins afterwards has all of them in its own scene.
    assert!(session.scene.find(destroyed).is_some());
    session.join();
    session.step_until("the late client", |s| {
        s.tank_counts() == [3, 3, 3] && targets(s, 2) == expected
    });

    // A match reset brings back the tanks, and leaves the targets as they are.
    let request = |session: &mut Session, change: fn(&mut ComponentGameState)| {
        let scene = session.peers[0].scene_mut();
        let state = scene.objects_with::<ComponentGameState>().next().unwrap();
        let _ = scene.write_component::<ComponentGameState, _>(state, change);
    };
    let reached = |session: &Session, phase| {
        let mut peers = session.peers.iter();
        peers.all(|peer| crate::game_state::game_phase(peer.scene()) == Some(phase))
    };
    request(&mut session, |state| state.finish_match_requested = true);
    session.step_until("the end", |s| reached(s, GamePhase::GameOver));
    request(&mut session, |state| state.restart_match_requested = true);
    session.step_until("the lobby", |s| reached(s, GamePhase::Lobby));
    request(&mut session, |state| {
        state.players_ready = true;
        state.start_match_requested = true;
    });
    session.step_until("the next match", |s| reached(s, GamePhase::Playing));
    steps(&mut session, 30);
    for peer in 0..3 {
        assert_eq!(targets(&session, peer), expected, "peer {peer}");
    }
}

#[test]
fn every_client_shows_the_hosts_tanks() {
    let mut session = Session::new();
    session.join();
    session.join();
    session.step_until("both clients", |s| s.tank_counts() == [3, 3, 3]);

    // The host drives, turns its turret, is hit and scores.
    session.peers[0].press_key(egui::Key::W);
    session.peers[0].press_key(egui::Key::D);
    steps(&mut session, 40);
    session.peers[0].release_key(egui::Key::W);
    session.peers[0].release_key(egui::Key::D);
    let tank = tank_of(&session, 0, 0);
    let turret = controller(&session, 0, tank).turret;
    let turned = UnitQuaternion::from_euler_angles(0.0, 1.0, 0.0);
    let scene = session.peers[0].scene_mut();
    let turret = turret.game_object(scene).unwrap();
    let _ = scene.write_component::<ComponentTransform, _>(turret, |turret| {
        turret.transform.rotation = turned;
    });
    let _ = scene.write_component::<ComponentHealth, _>(tank, |health| {
        health.current_health = 35.0;
    });
    let _ = scene.write_component::<ComponentCombatStats, _>(tank, |stats| {
        (stats.kills, stats.deaths, stats.assists, stats.score) = (4, 3, 2, 500);
    });
    let _ = scene.write_component::<ComponentTankController, _>(tank, |tank| tank.ammo = 2);
    steps(&mut session, 60);
    let expected = session.peers[0].scene().world_transform(tank);
    for client in [1, 2] {
        let shown = tank_of(&session, client, 0);
        let scene = session.peers[client].scene();
        let at = scene.world_transform(shown);
        assert!((at.position - expected.position).magnitude() < 1e-3);
        assert!(at.rotation.angle_to(&expected.rotation) < 1e-3);
        assert_eq!(at.scale, expected.scale);
        let controller = controller(&session, client, shown);
        assert_eq!(controller.ammo, 2);
        let turret = controller.turret.game_object(scene).unwrap();
        let on_host = session.peers[0].scene().transform(
            self::controller(&session, 0, tank)
                .turret
                .game_object(session.peers[0].scene())
                .unwrap(),
        );
        assert!(scene.transform(turret).rotation.angle_to(&on_host.rotation) < 1e-3);
        let health =
            scene.read_component::<ComponentHealth, _, _>(shown, |health| health.current_health);
        assert_eq!(health, Some(35.0));
        let stats = scene
            .read_component::<ComponentCombatStats, _, _>(shown, Clone::clone)
            .unwrap();
        assert_eq!(
            (stats.kills, stats.deaths, stats.assists, stats.score),
            (4, 3, 2, 500)
        );
    }

    // A tank destroyed on the host is down on the clients, and comes back
    // when it does there.
    let alive = |session: &Session, peer: usize| {
        let tank = tank_of(session, peer, 0);
        let scene = session.peers[peer].scene();
        scene
            .read_component::<ComponentRespawnState, _, _>(tank, |state| state.alive)
            .unwrap()
    };
    let _ = session.peers[0]
        .scene_mut()
        .write_component::<ComponentRespawnState, _>(tank, |state| {
            state.respawn_delay = 0.2;
            state.request_death();
        });
    session.step_until("its end", |s| (0..3).all(|peer| !alive(s, peer)));
    session.step_until("its return", |s| (0..3).all(|peer| alive(s, peer)));
}

#[test]
fn a_clients_camera_goes_along_when_their_tank_respawns() {
    let mut session = Session::new();
    session.join();
    session.step_until("the client", |s| s.tank_counts() == [2, 2]);
    let own = tank_of(&session, 1, 1);
    let (camera, _) = session.peers[1].scene().main_camera().unwrap();
    let offset = |s: &Session| place(s, 1, camera) - place(s, 1, own);
    steps(&mut session, 30);
    let before = offset(&session);

    // The host puts the tank elsewhere and protects it, which locks it.
    let tank = tank_of(&session, 0, 1);
    let scene = session.peers[0].scene_mut();
    crate::spawn::place_at(scene, tank, &Transform::from_xyz(60.0, 0.0, 60.0));
    let _ = scene.write_component::<ComponentRespawnState, _>(tank, |state| {
        state.invulnerability_remaining = 100.0;
    });
    steps(&mut session, 30);
    assert!((place(&session, 1, own) - vec3(60.0, 0.0, 60.0)).magnitude() < 1e-3);
    let after = offset(&session);
    assert!((after - before).magnitude() < 0.1, "{before:?} {after:?}");
}

#[test]
fn a_winner_who_leaves_has_still_won() {
    let mut session = Session::new();
    session.join();
    session.join();
    for peer in &mut session.peers {
        let scene = peer.scene_mut();
        let rules = scene.create(None, None);
        scene.add_component(rules, ComponentMatchRules::default());
    }
    session.step_until("both clients", |s| s.tank_counts() == [3, 3, 3]);
    let winner = MatchWinner::Player(session.peers[0].scene().uuid(tank_of(&session, 0, 2)));
    let scene = session.peers[0].scene_mut();
    let rules = scene.objects_with::<ComponentMatchRules>().next().unwrap();
    let _ = scene.write_component::<ComponentMatchRules, _>(rules, |rules| {
        rules.outcome = Some(MatchOutcome {
            winner,
            end: MatchEnd::KillLimit,
        });
    });
    session.peers.remove(2);
    session.step_until("the winner to leave", |s| s.tank_counts() == [2, 2]);
    steps(&mut session, 20);
    let outcome = crate::match_rules::match_rules(session.peers[1].scene())
        .unwrap()
        .outcome()
        .unwrap();
    assert!(
        matches!(outcome.winner, MatchWinner::Player(_)),
        "{outcome:?}"
    );
}

#[test]
fn a_clients_match_is_the_hosts() {
    let mut session = Session::new();
    for peer in [0, 1] {
        if peer == 1 {
            session.join();
        }
        let scene = session.peers[peer].scene_mut();
        let rules = scene.create(None, None);
        scene.add_component(
            rules,
            ComponentMatchRules {
                mode: MATCH_MODE_FREE_FOR_ALL,
                ..Default::default()
            },
        );
    }
    session.step_until("the client", |s| s.tank_counts() == [2, 2]);
    let state = |session: &Session, peer: usize| {
        let scene = session.peers[peer].scene();
        let (_, state) = scene.query::<ComponentGameState>().next().unwrap();
        *state
    };
    // The client's own wishes do not end the match.
    let scene = session.peers[1].scene_mut();
    let object = scene.objects_with::<ComponentGameState>().next().unwrap();
    let _ = scene.write_component::<ComponentGameState, _>(object, |state| {
        state.finish_match_requested = true;
        state.players_ready = true;
    });
    steps(&mut session, 120);
    assert_eq!(state(&session, 1).current_phase(), GamePhase::Playing);
    assert!(!state(&session, 1).players_ready);
    let clock = |session: &Session, peer: usize| {
        let rules = crate::match_rules::match_rules(session.peers[peer].scene()).unwrap();
        rules.elapsed()
    };
    let (host, client) = (clock(&session, 0), clock(&session, 1));
    assert!(host > 1.0 && (host - client).abs() < 0.2, "{host} {client}");

    // The host's own tank wins. Each peer has its own id for it.
    let tank = tank_of(&session, 0, 0);
    let _ = session.peers[0]
        .scene_mut()
        .write_component::<ComponentCombatStats, _>(tank, |stats| stats.kills = 20);
    session.step_until("the end of the match", |s| {
        state(s, 1).current_phase() == GamePhase::GameOver
    });
    steps(&mut session, 10);
    for peer in [0, 1] {
        let scene = session.peers[peer].scene();
        let outcome = crate::match_rules::match_rules(scene).unwrap().outcome();
        let winner = MatchWinner::Player(scene.uuid(tank_of(&session, peer, 0)));
        assert_eq!(outcome.unwrap().winner, winner);
    }
}

#[test]
fn a_client_that_asks_for_the_menu_leaves_the_session() {
    let mut session = Session::new();
    session.join();
    session.step_until("the client", |s| s.tank_counts() == [2, 2]);
    super::return_to_menu(session.peers[1].scene_mut());
    session.step_until("the client to leave", |s| s.tank_counts() == [1, 1]);
    let phase = |peer: usize| crate::game_state::game_phase(session.peers[peer].scene());
    assert_eq!(phase(0), Some(GamePhase::Playing));
    assert_eq!(phase(1), Some(GamePhase::MainMenu));
    assert_eq!(session.peers[1].resources().network.local_id(), None);
}

#[test]
fn players_are_admitted_one_free_spawn_point_at_a_time() {
    let assets = TestAssets::sandbox();
    let registries = assets.registries();
    registries.reload_types(|types| crate::plugin_main(types));
    let mut scene = session_scene(&registries);
    let mut session = ComponentTankSession::default();
    let slots = |session: &ComponentTankSession| {
        let entries = session.roster.0.iter();
        entries
            .map(|entry| (entry.player, entry.slot))
            .collect::<Vec<_>>()
    };

    session.admit(&scene, &[7, 8, 9]);
    assert_eq!(slots(&session), [(7, 0)]);
    session.admit(&scene, &[7, 8, 9]);
    assert_eq!(slots(&session), [(7, 0), (8, 1)]);
    session.admit(&scene, &[7, 9]);
    assert_eq!(slots(&session), [(7, 0), (9, 1)], "a left place is free");

    // Nobody joins a side whose points are all taken, until one is free. The
    // host's point stays taken after its tank has left it.
    let own = own_tank(&scene);
    let points: Vec<_> = scene.objects_with::<ComponentSpawnPoint>().collect();
    for point in points {
        let _ = scene.write_component::<ComponentSpawnPoint, _>(point, |spawn| {
            spawn.active = spawn.team == SPAWN_TEAM_ANY && spawn.order == 0;
        });
    }
    session.admit(&scene, &[7, 9, 10]);
    assert_eq!(slots(&session), [(7, 0), (9, 1)]);
    scene.set_world_transform(own, Transform::from_xyz(50.0, 0.0, 0.0).matrix());
    session.admit(&scene, &[7, 9, 10]);
    assert_eq!(slots(&session), [(7, 0), (9, 1)]);
    let points: Vec<_> = scene.objects_with::<ComponentSpawnPoint>().collect();
    for point in points {
        let _ = scene.write_component::<ComponentSpawnPoint, _>(point, |spawn| {
            spawn.active = true;
        });
    }
    session.admit(&scene, &[7, 9, 10]);
    assert_eq!(slots(&session), [(7, 0), (9, 1), (10, 2)]);
}

#[test]
fn the_command_line_names_the_session() {
    let launch = |args: &[&str]| Launch::from_args(args.iter().map(|arg| arg.to_string()));
    let address = |text: &str| text.parse().unwrap();
    assert_eq!(launch(&[]), Ok(None));
    assert_eq!(launch(&["--verbose", "arena"]), Ok(None));
    assert_eq!(
        launch(&["--host"]),
        Ok(Some(Launch::Host(address("0.0.0.0:7777"))))
    );
    assert_eq!(
        launch(&["--host", "127.0.0.1:9000"]),
        Ok(Some(Launch::Host(address("127.0.0.1:9000"))))
    );
    assert_eq!(
        launch(&["--join", "10.0.0.2:7777"]),
        Ok(Some(Launch::Join(address("10.0.0.2:7777"))))
    );
    assert!(launch(&["--join"]).is_err());
    assert!(launch(&["--join", "nowhere"]).is_err());
}

/// A round of `shooter` hits `target` in the simulation of `peer` alone.
fn hit(session: &mut Session, peer: usize, shooter: GameObject, target: GameObject, damage: f32) {
    let peer = &mut session.peers[peer];
    // A tank that has just joined cannot be hurt yet.
    let _ = peer
        .scene_mut()
        .write_component::<ComponentRespawnState, _>(target, |state| {
            state.invulnerability_remaining = 0.0;
        });
    let mut network = std::mem::take(&mut peer.resources_mut().network);
    apply_projectile_damage(
        peer.scene_mut(),
        &mut network,
        target,
        damage,
        Some(shooter),
    );
    peer.resources_mut().network = network;
}

/// The kills, deaths, assists and score of every player at `peer`.
fn scoreboard(session: &Session, peer: usize) -> Vec<[u32; 4]> {
    let scene = session.peers[peer].scene();
    (0..session.peers.len())
        .map(|of| {
            scene
                .read_component::<ComponentCombatStats, _, _>(tank_of(session, peer, of), |stats| {
                    [stats.kills, stats.deaths, stats.assists, stats.score]
                })
                .unwrap()
        })
        .collect()
}

/// Who killed whom in the kill feed at `peer`, newest first.
fn kill_feed(session: &Session, peer: usize) -> Vec<(Option<Uuid>, Uuid)> {
    let scene = session.peers[peer].scene();
    scene
        .read_component::<ComponentKillFeed, _, _>(own_tank(scene), |feed| {
            let entries = feed.entries();
            entries
                .map(|entry| (entry.killer_id, entry.victim_id))
                .collect()
        })
        .unwrap()
}

/// A host and `clients` clients, each with a kill feed. Every other player is
/// on the host's side.
fn feed_session(clients: usize) -> Session {
    let mut session = Session::new();
    for client in 1..=clients {
        session.join();
        let everyone = vec![client + 1; client + 1];
        session.step_until("a client", |s| s.tank_counts() == everyone);
    }
    for peer in &mut session.peers {
        let own = own_tank(peer.scene());
        let feed = ComponentKillFeed::default();
        peer.scene_mut().add_component(own, feed);
    }
    session
}

#[test]
fn the_hosts_kills_name_the_same_players_on_every_peer() {
    let mut session = feed_session(2);
    let [host, enemy, mate] = [0, 1, 2].map(|of| tank_of(&session, 0, of));
    // Each peer's own tank is a different one of the three.
    hit(&mut session, 0, host, enemy, 40.0);
    hit(&mut session, 0, mate, enemy, 100.0);
    hit(&mut session, 0, enemy, mate, 100.0);
    hit(&mut session, 0, enemy, host, 100.0);
    let expected = [[0, 1, 1, 50], [2, 1, 0, 200], [1, 1, 0, 100]];
    assert_eq!(scoreboard(&session, 0), expected);
    let mut counted = [0, 0];
    for _ in 0..60 {
        session.step();
        for client in [1, 2] {
            // The snapshots alone count, so no kill is ever counted twice.
            let kills = scoreboard(&session, client)[1][0];
            assert!(kills >= counted[client - 1] && kills <= 2, "{kills}");
            counted[client - 1] = kills;
        }
    }
    for peer in 0..3 {
        assert_eq!(scoreboard(&session, peer), expected, "peer {peer}");
        let id = |of| {
            let scene = session.peers[peer].scene();
            scene.uuid(tank_of(&session, peer, of))
        };
        assert_eq!(
            kill_feed(&session, peer),
            [
                (Some(id(1)), id(0)),
                (Some(id(1)), id(2)),
                (Some(id(2)), id(1))
            ],
            "peer {peer}"
        );
    }
}

#[test]
fn the_kill_that_ends_the_match_is_in_every_kill_feed() {
    let mut session = feed_session(1);
    for peer in &mut session.peers {
        let rules = peer.scene_mut().create(None, None);
        let limit = ComponentMatchRules {
            kill_limit: 1,
            ..Default::default()
        };
        peer.scene_mut().add_component(rules, limit);
    }
    // The rules' first update starts the match.
    session.step();
    let [host, client] = [0, 1].map(|of| tank_of(&session, 0, of));
    hit(&mut session, 0, host, client, 100.0);
    session.step_until("the end of the match", |s| {
        s.peers
            .iter()
            .all(|peer| crate::game_state::game_phase(peer.scene()) == Some(GamePhase::GameOver))
    });
    steps(&mut session, 20);
    for peer in [0, 1] {
        assert_eq!(kill_feed(&session, peer).len(), 1, "peer {peer}");
        assert_eq!(scoreboard(&session, peer), [[1, 0, 0, 100], [0, 1, 0, 0]]);
    }
}

#[test]
fn a_kill_of_an_authored_target_names_it_on_every_peer() {
    let mut session = feed_session(1);
    let target = Uuid::from_u128(0x7a57);
    for peer in &mut session.peers {
        let id = ComponentID {
            id: target,
            name: "Target".to_string(),
            ..Default::default()
        };
        let object = peer.scene_mut().create(Some(id), None);
        let health = ComponentHealth::default();
        peer.scene_mut().add_component(object, health);
    }
    let object = session.peers[0].scene().find(target).unwrap();
    let client = tank_of(&session, 0, 1);
    hit(&mut session, 0, client, object, 100.0);
    steps(&mut session, 30);
    for peer in [0, 1] {
        let scene = session.peers[peer].scene();
        let killer = scene.uuid(tank_of(&session, peer, 1));
        assert_eq!(kill_feed(&session, peer), [(Some(killer), target)]);
    }
}

#[test]
fn a_client_cannot_make_a_kill() {
    let mut session = feed_session(2);
    // Its own scene has one that the host's does not.
    let [host, client] = [0, 1].map(|of| tank_of(&session, 1, of));
    hit(&mut session, 1, client, host, 100.0);
    // It also sends one, along every route that needs no network object.
    let id = |of: usize| session.peers[of].resources().network.local_id().unwrap();
    let kill = SandboxMessage::Kill {
        killer: Some(NetCombatant::Player(id(1))),
        victim: NetCombatant::Player(id(0)),
    };
    let other = id(2);
    let network = &mut session.peers[1].resources_mut().network;
    for relay in [Relay::ToAll, Relay::ToHost, Relay::ToPeer(other)] {
        assert!(network.send_via(relay, kill.clone()));
    }
    steps(&mut session, 60);
    for peer in 0..3 {
        assert_eq!(kill_feed(&session, peer), [], "peer {peer}");
        assert_eq!(scoreboard(&session, peer), [[0; 4]; 3], "peer {peer}");
    }
}

#[test]
fn a_client_cannot_speak_for_the_host() {
    let mut session = feed_session(2);
    steps(&mut session, 30);

    // It owns a network object, whose owner may send to every other peer.
    let mut scene = session.registries.scene();
    let root = scene.create(None, None);
    scene.add_component(root, ComponentNetworkObject::default());
    let prefab = session
        .registries
        .assets()
        .create("owned".to_string(), scene.create_prefab(root))
        .unwrap();
    let peer = &mut session.peers[1];
    let mut network = std::mem::take(&mut peer.resources_mut().network);
    let owned = network.instantiate_prefab(peer.scene_mut(), prefab);
    peer.resources_mut().network = network;
    let relay = Relay::ToOwnerOf(owned.unwrap());
    session.step_until("the object", |s| {
        s.peers.iter().all(|peer| {
            let objects = peer.scene().objects_with::<ComponentNetworkObject>();
            objects.count() == 1
        })
    });

    // A match in which the other client's tank is elsewhere and has scored,
    // an empty session, and a shot nobody fired.
    let id = |of: usize| session.peers[of].resources().network.local_id().unwrap();
    let (host, other) = (id(0), id(2));
    let own = tank_of(&session, 1, 1);
    let scene = session.peers[1].scene_mut();
    let away = Transform::from_xyz(90.0, 0.0, 90.0);
    scene.set_world_transform(own, away.matrix());
    let _ = scene.write_component::<ComponentCombatStats, _>(own, |stats| stats.kills = 9);
    let snapshot = MatchSnapshot::of(scene, 1.0e6, &[(host, own), (other, own)]);
    assert_eq!(snapshot.tanks.len(), 2);
    let shot = CombatEvents {
        time: 0.0,
        events: vec![CombatEvent::Fired {
            round: 1,
            shooter: None,
            input: 0,
            position: vec3(0.0, 1.0, 0.0),
            rotation: UnitQuaternion::identity(),
            direction: Vec3::z(),
            speed: 1.0,
            lifetime: 5.0,
            radius: 0.2,
        }],
    };
    let places = |session: &Session| [0, 1, 2].map(|of| place(session, 2, tank_of(session, 2, of)));
    let before = places(&session);
    let network = &mut session.peers[1].resources_mut().network;
    assert!(network.send_via(relay, snapshot));
    assert!(network.send_via(relay, Roster::default()));
    assert!(network.send_via(relay, shot));
    for _ in 0..60 {
        session.step();
        std::thread::sleep(Duration::from_millis(1));
        assert_eq!(session.tank_counts(), [3, 3, 3]);
        assert_eq!(places(&session), before);
        assert_eq!(scoreboard(&session, 2), [[0; 4]; 3]);
        assert!(rounds(&session, 2).is_empty());
    }
}
