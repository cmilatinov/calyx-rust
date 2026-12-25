use super::*;

/// Stands for the engine this test binary does not link.
struct TestEngine;

inventory::submit! {
    EngineBuildId(TypeId::of::<TestEngine>())
}

#[test]
fn plugin_registering_through_this_engine_links_it() {
    let mut types = TypeRegistry::new();
    let build = register_plugin(&mut types, |types| types.register_crate("no_such_crate"));
    assert_eq!(build, PluginEngineBuild::Same);
}

#[test]
fn plugin_registering_through_another_engine_is_detected() {
    let mut handoff = PluginHandoff::default();
    handoff.begin();
    // Another engine build's id is just a different `TypeId`.
    handoff.registering_engine = Some(TypeId::of::<PluginHandoff>());
    assert_eq!(handoff.engine_build(), PluginEngineBuild::Other);
}

#[test]
fn plugin_that_never_reports_its_engine_is_unknown() {
    let mut types = TypeRegistry::new();
    register_plugin(&mut types, |types| types.register_crate("no_such_crate"));
    // An assembly built before the marker existed, or one that skips
    // `register_crate`, leaves it unset for the next load.
    assert_eq!(
        register_plugin(&mut types, |_| {}),
        PluginEngineBuild::Unknown
    );
}

#[test]
fn a_plugin_load_starts_a_new_registration_pass() {
    let mut types = TypeRegistry::new();
    register_plugin(&mut types, |_| {});
    register_plugin(&mut types, |_| {});
    assert_eq!(types.identities.generation, 2);
}
