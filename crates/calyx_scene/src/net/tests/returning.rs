//! A peer that comes back. Over Steam it has the same id as before.

use super::*;
use crate::net::NetEvent;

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

/// Over Steam a peer whose game crashed can be back before the host knows that it was gone.
#[test]
fn a_peer_that_is_back_at_once_starts_anew() {
    let (mut harness, _) = setup_spawn_harness("net_back_at_once_test_prefab");
    fn host(harness: &mut TestHarness) -> &mut Network {
        &mut harness.host_mut().resources.network
    }
    // As the transport of Steam does it.
    let connect = |harness: &mut TestHarness| {
        let server = host(harness).server.as_mut().unwrap();
        let before = server.id_range(77);
        server.server.remove_connection(77);
        server.server.add_connection(77);
        let range = |harness: &TestHarness| {
            let server = harness.host().resources.network.server.as_ref();
            server.unwrap().id_range(77)
        };
        assert!(pump_until(harness, |it| range(it) != before));
        let events = host(harness).take_events();
        let was_here =
            |event: &NetEvent| matches!(event, NetEvent::PeerDisconnected { peer: 77, .. });
        let is_here = |event: &NetEvent| *event == NetEvent::PeerConnected { peer: 77 };
        (
            events.iter().position(was_here),
            events.iter().position(is_here),
        )
    };
    host(&mut harness).take_events();
    assert_eq!(connect(&mut harness), (None, Some(0)));
    assert_eq!(connect(&mut harness), (Some(0), Some(1)));
    let peers = harness.host().resources.network.peers();
    assert_eq!(peers.iter().filter(|&&peer| peer == 77).count(), 1);
}

#[test]
fn only_what_belongs_to_nobody_any_more_is_left_behind() {
    let (mut harness, prefab_refs) = setup_spawn_harness("net_left_behind_test_prefab");
    let peers = [0, 1].map(|it| harness.client(it).resources.network.local_id.unwrap());
    let (object, id) = spawn_from_client(&mut harness, 0, prefab_refs[1].clone());
    let (_, given) = spawn_from_client(&mut harness, 0, prefab_refs[1].clone());
    let gives = GameMessage::TransferOwnership {
        network_object_id: given,
        from_client_id: peers[0],
        to_client_id: peers[1],
    };
    let client = harness.client_mut(0);
    client
        .resources
        .network
        .client
        .send_message(&gives)
        .unwrap();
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
