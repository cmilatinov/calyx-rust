use super::TankInput;
use calyx_engine::net::Network;
use nalgebra_glm::vec3;

#[test]
fn an_input_reaches_the_host_unchanged() {
    let sent = TankInput {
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
