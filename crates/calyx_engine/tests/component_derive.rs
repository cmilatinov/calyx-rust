//! `#[component]` must expand without any engine trait, or `serde`, in
//! scope. This file deliberately imports nothing; it names the attribute by
//! path.

#[calyx_engine::component(uuid = "5d0f3a51-2b8e-4c0e-9a57-1f6a0f9e2c41")]
#[derive(Default)]
struct ComponentProbe {
    value: f32,
}

#[test]
fn component_attribute_expands_without_traits_in_scope() {
    let probe = ComponentProbe::default();
    let component: &dyn calyx_engine::component::Component = &probe;
    let restored = component
        .deserialize(&serde_json::json!({ "value": 2.5 }))
        .expect("well-formed probe data deserializes");
    let restored = restored
        .downcast::<ComponentProbe>()
        .unwrap_or_else(|_| panic!("deserialize returns the declared component type"));
    assert_eq!(restored.value, 2.5);

    let Err(err) = component.deserialize(&serde_json::json!({ "value": "high" })) else {
        panic!("malformed probe data must not deserialize");
    };
    assert!(
        err.to_string()
            .contains("invalid type: string \"high\", expected f32"),
        "unexpected error message: {err}"
    );
}

#[test]
fn component_attribute_keeps_the_declared_uuid() {
    use calyx_engine::utils::TypeUuid;
    assert_eq!(
        ComponentProbe::type_uuid().to_string(),
        "5d0f3a51-2b8e-4c0e-9a57-1f6a0f9e2c41"
    );
}
