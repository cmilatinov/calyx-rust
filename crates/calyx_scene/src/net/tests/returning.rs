//! A peer that comes back. Over Steam it has the same id as before.

use super::*;

/// The ids of the network objects in `scene`.
fn ids(scene: &Scene) -> Vec<u64> {
    let id = |object| scene.read_component(object, |it: &ComponentNetworkObject| it.id);
    let mut ids: Vec<_> = scene.objects().filter_map(id).collect();
    ids.sort_unstable();
    ids
}

/// What it spawned the first time is not mixed up with what it spawns now, for nobody.
#[test]
fn a_peer_that_comes_back_with_the_same_id_is_seen_once() {
    let name = "net_same_id_test_prefab";
    let (mut harness, prefab_refs) = setup_spawn_harness_with(name, add_camera);
    let address = harness.host().resources.network.host_addr().unwrap();
    let network = &mut harness.client_mut(0).resources.network;
    let id = network.local_id.unwrap();
    let (_, before) = spawn_from_client(&mut harness, 0, prefab_refs[1].clone());
    let all_have = |harness: &TestHarness, expected: &[u64]| {
        let mut scenes = harness
            .contexts
            .iter()
            .map(|ctx| ctx.scenes.current_scene());
        scenes.all(|scene| ids(scene) == expected)
    };
    assert!(pump_until(&mut harness, |it| all_have(it, &[before])));

    let returning = harness.client_mut(0);
    let scene = returning.scenes.current_scene_mut();
    let own = network_object(scene, before).unwrap();
    scene.delete(own);
    scene.flush_deletes();
    returning.resources.network.always_be(id);
    returning.resources.network.leave();
    returning.resources.network.connect(address).unwrap();
    let is_back = |harness: &TestHarness| harness.client(0).resources.network.local_id == Some(id);
    assert!(pump_until(&mut harness, is_back));
    let (_, now) = spawn_from_client(&mut harness, 0, prefab_refs[1].clone());
    assert_ne!(before, now, "ids are never given twice");
    let is_seen = |harness: &TestHarness| ids(harness.host().scenes.current_scene()).contains(&now);
    assert!(pump_until(&mut harness, is_seen));

    // The host takes away what is left behind, for everyone.
    let host = harness.host_mut();
    let scene = host.scenes.current_scene_mut();
    let network = &mut host.resources.network;
    let objects: Vec<_> = scene.objects().collect();
    let left = objects
        .into_iter()
        .filter(|&it| network.is_left_behind(scene, it));
    let left: Vec<_> = left.collect();
    assert_eq!(left.len(), 1);
    assert!(network.destroy_game_object(scene, left[0]));
    assert!(pump_until(&mut harness, |it| all_have(it, &[now])));

    // Nor does one that joins later hear of it.
    let late = harness.add_client();
    register_camera_prefab(harness.client_mut(late), name);
    assert!(pump_until(&mut harness, |it| all_have(it, &[now])));
    let peers = harness.host().resources.network.peers();
    let others: HashSet<_> = peers.iter().copied().collect();
    assert_eq!((peers.len(), others.len()), (3, 3), "nobody is there twice");
}

/// The host hears of both in one tick, and still has the ranges from before.
#[test]
fn peers_that_come_back_together_see_each_other_once() {
    let mut harness = TestHarness::new(2);
    assert!(harness.wait_connected());
    let address = harness.host().resources.network.host_addr().unwrap();
    let is_in = |ctx: &GameContext| ctx.resources.network.local_id.is_some();
    assert!(pump_until(&mut harness, |it| it.contexts.iter().all(is_in)));
    for client in 0..2 {
        let network = &mut harness.client_mut(client).resources.network;
        network.always_be(network.local_id.unwrap());
        network.leave();
    }
    let are_gone = |it: &TestHarness| it.host().resources.network.peers().is_empty();
    assert!(pump_until(&mut harness, are_gone));
    for client in 0..2 {
        let network = &mut harness.client_mut(client).resources.network;
        network.connect(address).unwrap();
    }
    let counts = |harness: &TestHarness| {
        let peers = harness.contexts.iter();
        let peers = peers.map(|ctx| ctx.resources.network.peers().len());
        peers.collect::<Vec<_>>()
    };
    let are_back = |it: &TestHarness| counts(it).iter().all(|&count| count >= 2);
    assert!(pump_until(&mut harness, are_back), "{:?}", counts(&harness));
    for _ in 0..20 {
        harness.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(counts(&harness), [2; 3]);
}

/// Lets a client give one of its objects to the peer `to`.
fn give(harness: &mut TestHarness, client: usize, network_object_id: u64, to: u64) {
    let network = &mut harness.client_mut(client).resources.network;
    let gives = GameMessage::TransferOwnership {
        network_object_id,
        from_client_id: network.local_id.unwrap(),
        to_client_id: to,
    };
    network.client.send_message(&gives).unwrap();
}

/// What a peer is given after it came back is its own, whoever spawned it.
#[test]
fn a_peer_that_came_back_can_be_given_what_it_had() {
    let (mut harness, prefab_refs) = setup_spawn_harness("net_given_back_test_prefab");
    let address = harness.host().resources.network.host_addr().unwrap();
    let peers = [0, 1].map(|it| harness.client(it).resources.network.local_id.unwrap());
    let mut spawn =
        |client| spawn_from_client(&mut harness, client, prefab_refs[client + 1].clone()).1;
    let (lent, kept, gift) = (spawn(0), spawn(0), spawn(1));
    let owner =
        |harness: &TestHarness, id| network_object_owner(harness.host().scenes.current_scene(), id);
    let all_here = |harness: &TestHarness| {
        [lent, kept, gift]
            .iter()
            .all(|&id| owner(harness, id).is_some())
    };
    assert!(pump_until(&mut harness, all_here));
    give(&mut harness, 0, lent, peers[1]);
    give(&mut harness, 1, gift, peers[0]);
    let are_given = |harness: &TestHarness| {
        (owner(harness, lent), owner(harness, gift)) == (Some(peers[1]), Some(peers[0]))
    };
    assert!(pump_until(&mut harness, are_given));

    let network = &mut harness.client_mut(0).resources.network;
    network.always_be(peers[0]);
    network.leave();
    let is_gone =
        |harness: &TestHarness| !harness.host().resources.network.peers().contains(&peers[0]);
    assert!(pump_until(&mut harness, is_gone));
    harness
        .client_mut(0)
        .resources
        .network
        .connect(address)
        .unwrap();
    let is_back =
        |harness: &TestHarness| harness.host().resources.network.peers().contains(&peers[0]);
    assert!(pump_until(&mut harness, is_back));
    let are_left = |harness: &TestHarness| {
        let host = harness.host();
        let scene = host.scenes.current_scene();
        [lent, kept, gift].map(|id| {
            let object = network_object(scene, id).unwrap();
            host.resources.network.is_left_behind(scene, object)
        })
    };
    assert_eq!(are_left(&harness), [false, true, true]);

    give(&mut harness, 1, lent, peers[0]);
    assert!(pump_until(&mut harness, |it| owner(it, lent) == Some(peers[0])));
    assert_eq!(are_left(&harness), [false, true, true]);
}

#[test]
fn only_what_belongs_to_nobody_any_more_is_left_behind() {
    let (mut harness, prefab_refs) = setup_spawn_harness("net_left_behind_test_prefab");
    let peers = [0, 1].map(|it| harness.client(it).resources.network.local_id.unwrap());
    let (object, id) = spawn_from_client(&mut harness, 0, prefab_refs[1].clone());
    let (_, given) = spawn_from_client(&mut harness, 0, prefab_refs[1].clone());
    give(&mut harness, 0, given, peers[1]);
    let is_given = |harness: &TestHarness| {
        network_object_owner(harness.host().scenes.current_scene(), given) == Some(peers[1])
    };
    assert!(pump_until(&mut harness, is_given));
    let client = harness.client(0);
    let scene = client.scenes.current_scene();
    let is_left = client.resources.network.is_left_behind(scene, object);
    assert!(!is_left, "only the host knows");

    let host = harness.host_mut();
    let scene = host.scenes.current_scene_mut();
    let copies = [id, given].map(|id| network_object(scene, id).unwrap());
    let network = &mut host.resources.network;
    assert!(
        !network.destroy_game_object(scene, copies[0]),
        "it belongs to another"
    );
    let are_left = |harness: &TestHarness| {
        let host = harness.host();
        let scene = host.scenes.current_scene();
        copies.map(|copy| host.resources.network.is_left_behind(scene, copy))
    };
    assert_eq!(are_left(&harness), [false; 2]);
    harness.client_mut(0).resources.network.leave();
    assert!(pump_until(&mut harness, |it| are_left(it)[0]));
    assert_eq!(are_left(&harness), [true, false]);
}
