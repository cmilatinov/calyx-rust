use crate::component::ComponentPointLight;
use crate::test_support::test_registries;
use crate::utils::TypeUuid;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[test]
fn reload_publishes_the_type_and_component_registries_together() {
    let registries = test_registries();
    let light = ComponentPointLight::type_uuid();
    assert!(registries.components().component(light).is_some());

    // A build without the point light: the component registry is rebuilt
    // from the reloaded types in the same call.
    registries.reload_types(|types| {
        types.types.remove(&light);
    });

    let pair = registries.type_registries();
    assert!(pair.types().type_info_by_id(light).is_none());
    assert!(pair.components().component(light).is_none());
    assert!(registries.components().component(light).is_none());
}

#[test]
fn every_clone_reads_the_reloaded_registries() {
    let registries = test_registries();
    let clone = registries.clone();
    let light = ComponentPointLight::type_uuid();
    registries.reload_types(|types| {
        types.types.remove(&light);
    });
    assert!(clone.types().type_info_by_id(light).is_none());
    assert!(clone
        .assets()
        .registries()
        .components()
        .component(light)
        .is_none());
}

#[test]
fn reload_continues_the_registration_passes() {
    let registries = test_registries();
    registries.reload_types(|types| types.begin_plugin_load());
    registries.reload_types(|types| types.begin_plugin_load());
    assert_eq!(registries.types().identities.generation, 2);
}

#[test]
fn reload_waits_for_readers_of_the_replaced_registries() {
    let registries = test_registries();
    let held = registries.components();
    let released = Arc::new(AtomicBool::new(false));
    let reader = {
        let released = released.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            // A reader keeps the registries it loaded across the reload.
            assert!(held.component(ComponentPointLight::type_uuid()).is_some());
            released.store(true, Ordering::SeqCst);
            drop(held);
        })
    };
    registries.reload_types(|types| {
        types.types.remove(&ComponentPointLight::type_uuid());
    });
    assert!(released.load(Ordering::SeqCst));
    reader.join().unwrap();
}
