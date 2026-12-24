use super::{ComponentRemoteTank, ComponentTankSession, Launch};
use crate::combat::ComponentCombatStats;
use crate::game_state::{ComponentGameState, GamePhase};
use crate::hud::ComponentTankHud;
use crate::projectile::ComponentProjectile;
use crate::spawn::{ComponentRespawnState, ComponentSpawnPoint, SPAWN_TEAM_ANY};
use crate::tank::ComponentTankController;
use calyx_engine::assets::AssetRef;
use calyx_engine::component::{ComponentCamera, ComponentMesh};
use calyx_engine::math::Transform;
use calyx_engine::registries::Registries;
use calyx_engine::scene::{GameObject, Prefab, Scene};
use calyx_engine::test_support::{HeadlessSceneRunner, TestAssets};
use calyx_engine::utils::Uuid;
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
                start.elapsed() < Duration::from_secs(20),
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

/// The tank of the first client on the host.
fn client_tank(session: &Session) -> GameObject {
    let scene = session.peers[0].scene();
    let (tank, _) = scene.query::<ComponentRemoteTank>().next().unwrap();
    tank
}

#[test]
fn a_clients_tank_moves_on_the_host_by_its_inputs_alone() {
    let mut session = Session::new();
    session.join();
    session.step_until("the client", |s| s.tank_counts() == [2, 2]);
    let position = |peer: &HeadlessSceneRunner, tank| peer.scene().world_transform(tank).position;
    let start = position(&session.peers[0], client_tank(&session));
    let host_start = position(&session.peers[0], own_tank(session.peers[0].scene()));

    // The host does not take the client's word for where its tank is.
    let scene = session.peers[1].scene_mut();
    let own = own_tank(scene);
    let away = Transform::from_xyz(200.0, 0.0, 0.0);
    scene.set_world_transform(own, away.matrix());
    for _ in 0..20 {
        session.step();
    }
    let placed = position(&session.peers[1], own);
    assert_eq!(position(&session.peers[0], client_tank(&session)), start);

    session.peers[1].press_key(egui::Key::W);
    for _ in 0..60 {
        session.step();
    }
    session.peers[1].release_key(egui::Key::W);
    for _ in 0..60 {
        session.step();
    }
    let driven = position(&session.peers[1], own) - placed;
    let simulated = position(&session.peers[0], client_tank(&session)) - start;
    assert!(driven.magnitude() > 3.0, "the client drove: {driven:?}");
    assert!(
        (driven - simulated).magnitude() < 0.05,
        "the host drove it as far: {simulated:?} for {driven:?}"
    );
    let host_tank = own_tank(session.peers[0].scene());
    assert_eq!(
        position(&session.peers[0], host_tank),
        host_start,
        "a client drives no tank but its own"
    );
}

#[test]
fn the_hosts_ammo_and_reload_decide_a_clients_shots() {
    let mut session = Session::new();
    session.join();
    session.step_until("the client", |s| s.tank_counts() == [2, 2]);
    let tank = client_tank(&session);
    let ammo = |session: &Session| {
        let scene = session.peers[0].scene();
        scene
            .read_component::<ComponentTankController, _, _>(tank, |tank| tank.ammo)
            .unwrap()
    };
    let set_ammo = |peer: &mut HeadlessSceneRunner, tank, ammo| {
        let _ = peer
            .scene_mut()
            .write_component::<ComponentTankController, _>(tank, |tank| {
                tank.ammo = ammo;
                tank.reload_remaining = tank.reload_duration;
            });
    };
    // The client claims plenty of ammo, while on the host it is reloading.
    let own = own_tank(session.peers[1].scene());
    set_ammo(&mut session.peers[1], own, 6);
    set_ammo(&mut session.peers[0], tank, 0);
    session.peers[1].press_key(egui::Key::Space);
    for _ in 0..30 {
        session.step();
    }
    let rounds = |session: &Session, peer: usize| {
        let scene = session.peers[peer].scene();
        scene.objects_with::<ComponentProjectile>().count()
    };
    assert!(rounds(&session, 1) > 0, "the client fires on its own peer");
    assert_eq!((rounds(&session, 0), ammo(&session)), (0, 0));

    session.step_until("the reload and a shot", |s| rounds(s, 0) == 1);
    let full = session.peers[0]
        .scene()
        .read_component::<ComponentTankController, _, _>(tank, |tank| tank.max_ammo);
    assert_eq!(Some(ammo(&session) + 1), full);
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
