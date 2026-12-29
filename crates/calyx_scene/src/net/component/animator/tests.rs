use super::*;
use crate::context::UpdatedScene;
use crate::input::InputState;
use crate::net::tests::{network_object, pump_until, setup_spawn_harness_with};
use crate::net::ComponentNetworkObject;
use crate::test_support::NetworkTestHarness;

/// Four of them make a network tick.
const FRAME: f64 = 1.0 / 120.0;

fn frame(harness: &mut NetworkTestHarness) {
    let mut state = InputState::default();
    let context = egui::Context::default();
    let input = Input::from_ctx(&context, None, &mut state, true);
    for ctx in &mut harness.contexts {
        let _ = ctx.update_scene(UpdatedScene::Current, &input);
        ctx.update_by(FRAME);
    }
}

/// A trigger lives for one frame of its owner. Every other peer gets it once, in whichever
/// frame of a tick that was, and also when the transition there is over at once.
#[test]
fn a_trigger_of_one_frame_reaches_the_other_peers_once() {
    let name = "net_animator_trigger_test_prefab";
    let (mut harness, prefab_refs) = setup_spawn_harness_with(name, |scene, root| {
        scene.add_component(root, ComponentAnimator::default());
        scene.add_component(root, ComponentNetworkAnimator::default());
    });
    let host = harness.host_mut();
    let scene = host.scenes.current_scene_mut();
    let own = host
        .resources
        .network
        .instantiate_prefab(scene, prefab_refs[0].clone())
        .unwrap();
    let id = |it: &ComponentNetworkObject| it.id;
    let id = scene.read_component(own, id).unwrap();
    let copy = |harness: &NetworkTestHarness, client: usize| {
        network_object(harness.client(client).scenes.current_scene(), id)
    };
    let are_there = |it: &NetworkTestHarness| (0..2).all(|client| copy(it, client).is_some());
    assert!(pump_until(&mut harness, are_there));
    let copies = [0, 1].map(|client| copy(&harness, client).unwrap());

    let trigger = Uuid::new_v4();
    let mut seen = [0; 2];
    // As the transition that waits for it does.
    let mut take_back = |harness: &mut NetworkTestHarness| {
        for (client, seen) in seen.iter_mut().enumerate() {
            let scene = harness.client_mut(client).scenes.current_scene_mut();
            let taken = scene.write_component(copies[client], |it: &mut ComponentAnimator| {
                it.parameters_mut().remove(&trigger).is_some()
            });
            *seen += u32::from(taken.unwrap());
        }
        seen
    };
    for _ in 0..60 {
        frame(&mut harness);
    }
    for pulse in 1..=8 {
        let set = |harness: &mut NetworkTestHarness, is_set: bool| {
            let scene = harness.host_mut().scenes.current_scene_mut();
            scene.write_component(own, |it: &mut ComponentAnimator| {
                let parameters = it.parameters_mut();
                if is_set {
                    parameters.insert(trigger, AnimationParameterValue::Trigger);
                } else {
                    parameters.remove(&trigger);
                }
            });
        };
        set(&mut harness, true);
        frame(&mut harness);
        set(&mut harness, false);
        // So that the next one is in another frame of its tick.
        for _ in 0..4 * 15 {
            take_back(&mut harness);
            frame(&mut harness);
        }
        assert_eq!(take_back(&mut harness), [pulse; 2]);
    }
}
