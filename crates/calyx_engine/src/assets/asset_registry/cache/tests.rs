use super::*;

/// A scene's mesh whose file is gone resolves every frame, so the missing
/// asset is reported once, not every frame; an unset (nil) reference is
/// not an error.
#[test]
fn a_missing_asset_is_reported_once() {
    let registries = crate::test_support::test_registries();
    let missing = Uuid::new_v4();
    let assets = registries.assets();
    assert!(assets.load_by_id::<Mesh>(missing).is_err());
    assert!(
        !assets.report_missing_asset(missing),
        "the load already reported it"
    );
    assert!(assets.report_missing_asset(Uuid::new_v4()));
    assert!(!assets.report_missing_asset(Uuid::nil()));
}
