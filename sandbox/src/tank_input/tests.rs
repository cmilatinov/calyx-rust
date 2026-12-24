use super::TankInput;
use calyx_engine::net::Network;
use nalgebra_glm::vec3;

#[test]
fn an_input_reaches_the_host_unchanged() {
    let sent = TankInput {
        number: 3,
        duration: 1.0 / 144.0,
        throttle: -0.5,
        steer: 1.0,
        aim_point: Some(vec3(3.25, 0.1, -7.5)),
        fire: true,
    };
    let mut network = Network::new(60.0);
    network.host("127.0.0.1:0".parse().unwrap()).unwrap();
    assert!(network.send(sent));

    let assets = calyx_engine::test_support::TestAssets::sandbox();
    let mut scene = calyx_engine::test_support::test_scene();
    network.update_scene(&mut scene, &assets.registries());

    let host = network.local_id().unwrap();
    assert_eq!(network.receive::<TankInput>(), vec![(host, sent)]);
}

#[test]
fn the_host_clamps_an_input_and_refuses_values_that_are_not_finite() {
    let input = TankInput {
        number: 1,
        duration: 0.1,
        throttle: 0.5,
        steer: -0.5,
        aim_point: Some(vec3(1.0, 2.0, 3.0)),
        fire: true,
    };
    assert_eq!(input.checked(), Some(input));
    let greedy = TankInput {
        duration: -1.0,
        throttle: 9.0,
        steer: -9.0,
        ..input
    };
    let clamped = TankInput {
        duration: 0.0,
        throttle: 1.0,
        steer: -1.0,
        ..input
    };
    assert_eq!(greedy.checked(), Some(clamped));

    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut inputs = [input; 6];
        inputs[0].duration = bad;
        inputs[1].throttle = bad;
        inputs[2].steer = bad;
        inputs[3].aim_point = Some(vec3(bad, 0.0, 0.0));
        inputs[4].aim_point = Some(vec3(0.0, bad, 0.0));
        inputs[5].aim_point = Some(vec3(0.0, 0.0, bad));
        for input in inputs {
            assert_eq!(input.checked(), None, "{input:?}");
        }
    }
}
