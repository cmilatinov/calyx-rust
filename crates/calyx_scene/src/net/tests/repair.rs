//! What a game uses to put right what a peer shows wrongly.

use super::*;
use crate::net::ComponentNetworkTransform;
use nalgebra_glm::{vec3, Vec3};

#[test]
fn the_host_sends_a_spawn_again_to_who_lost_it() {
    let (mut harness, prefab_refs) =
        setup_spawn_harness_with("net_spawn_again_test_prefab", add_camera);
    let host = harness.host_mut();
    let scene = host.scenes.current_scene_mut();
    let network = &mut host.resources.network;
    let spawned = network
        .instantiate_prefab(scene, prefab_refs[0].clone())
        .expect("the host spawns it");
    let read_id = |it: &ComponentNetworkObject| it.id;
    let id = scene.read_component(spawned, read_id).unwrap();
    let camera = ComponentCamera::type_uuid();
    assert!(network.set_component_enabled(scene, spawned, camera, false));
    let shown = |harness: &TestHarness, client: usize| {
        camera_enabled(harness.client(client).scenes.current_scene(), id)
    };
    let both_have_it =
        |harness: &TestHarness| [0, 1].map(|it| shown(harness, it)) == [Some(false); 2];
    assert!(pump_until(&mut harness, both_have_it));

    let scene = harness.client_mut(0).scenes.current_scene_mut();
    let copy = network_object(scene, id).unwrap();
    scene.delete(copy);
    scene.flush_deletes();
    assert_eq!(shown(&harness, 0), None);
    let peers = [0, 1].map(|it| harness.client(it).resources.network.local_id.unwrap());
    let network = &mut harness.host_mut().resources.network;
    // The second one still has it, and does not get another.
    for peer in peers {
        assert!(network.spawn_again(peer, id));
    }
    assert!(
        !network.spawn_again(peers[0], id + 100),
        "nobody spawned it"
    );
    assert!(pump_until(&mut harness, both_have_it));
    for client in [0, 1] {
        let scene = harness.client(client).scenes.current_scene();
        assert_eq!(count_network_object(scene, id), 1);
    }
    let network = &mut harness.client_mut(0).resources.network;
    assert!(!network.spawn_again(peers[1], id), "only the host can");
}

#[test]
fn arrivals_say_that_one_came_as_another_left() {
    let mut harness = TestHarness::new(2);
    assert!(harness.wait_connected());
    let counts = |harness: &TestHarness| {
        [harness.host(), harness.client(1)].map(|ctx| {
            let network = &ctx.resources.network;
            (network.arrivals(), network.peers().len())
        })
    };
    let settled = |harness: &TestHarness| counts(harness).iter().all(|(_, peers)| *peers == 2);
    assert!(pump_until(&mut harness, settled));
    let before = counts(&harness);

    harness.add_client();
    harness.client_mut(0).resources.network.leave();
    let all_heard = |harness: &TestHarness| {
        let after = counts(harness).into_iter().zip(before);
        after
            .into_iter()
            .all(|(now, before)| now == (before.0 + 1, 2))
    };
    assert!(
        pump_until(&mut harness, all_heard),
        "{before:?} became {:?}",
        counts(&harness)
    );
}

#[test]
fn a_transform_that_starts_anew_goes_where_the_owner_has_it() {
    let (mut harness, prefab_refs) =
        setup_spawn_harness_with("net_start_anew_test_prefab", |scene, root| {
            scene.add_component(root, ComponentNetworkTransform::default());
        });
    let host = harness.host_mut();
    let scene = host.scenes.current_scene_mut();
    let network = &mut host.resources.network;
    let there = Transform::from_xyz(4.0, 0.0, 0.0);
    let spawned = network.instantiate_prefab_at(scene, prefab_refs[0].clone(), there);
    let read_id = |it: &ComponentNetworkObject| it.id;
    let id = scene.read_component(spawned.unwrap(), read_id).unwrap();
    let copy = |harness: &TestHarness| network_object(harness.client(0).scenes.current_scene(), id);
    assert!(pump_until(&mut harness, |harness| copy(harness).is_some()));

    let copy = copy(&harness).unwrap();
    let scene = harness.client_mut(0).scenes.current_scene_mut();
    let restarts = scene.write_component(copy, |it: &mut ComponentNetworkTransform| {
        it.start_anew();
        it.restarts()
    });
    assert_eq!(restarts, Some(1));
    let is_there = |harness: &TestHarness| {
        let scene = harness.client(0).scenes.current_scene();
        let place: Vec3 = scene.world_transform(copy).position;
        (place - vec3(4.0, 0.0, 0.0)).norm() < 0.01
    };
    assert!(pump_until(&mut harness, is_there));
}

#[test]
fn more_syncs_than_a_tick_carries_do_not_hold_up_what_must_arrive() {
    let mut net = TestNetwork::new();
    assert!(net.connect());
    net.pump_until_drained();
    let route = MessageRoute {
        network_object_id: 777,
        component_uuid: SYNCED_COMPONENT,
    };
    // Larger than what the syncs leave of a tick.
    let must_arrive = GameMessage::SnapshotComponent {
        network_object_id: route.network_object_id,
        component_uuid: route.component_uuid,
        data: vec![0; 3000],
    };
    let server = net.server.server.as_mut().unwrap();
    server.broadcast_message(&must_arrive).unwrap();
    for tick in 0..10 {
        // A tick carries 60 000 bytes.
        for id in 0..100 {
            let sync = GameMessage::SyncComponent {
                time: f64::from(tick),
                network_object_id: id,
                from_client_id: 1,
                component_uuid: SYNCED_COMPONENT,
                data: vec![0; 1000],
            };
            let server = net.server.server.as_mut().unwrap();
            server.broadcast_message(&sync).unwrap();
        }
        net.pump();
        std::thread::sleep(Duration::from_millis(1));
    }
    struct Arrived;
    impl MessageHandler<bool> for Arrived {
        fn handle_message(
            &mut self,
            seen: &mut bool,
            _: MessageSender,
            message: &GameMessage,
        ) -> MessageHandlerResult {
            *seen |= matches!(message, GameMessage::SnapshotComponent { .. });
            MessageHandlerResult::Consume
        }
    }
    let mut seen = false;
    let queue = &mut net.clients[0].queue;
    queue.receive_messages(Some(route), &mut seen, &mut Arrived);
    assert!(seen, "it waits behind the syncs");
}
