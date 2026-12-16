use super::ActiveSceneState;
use std::path::PathBuf;

#[test]
fn active_scene_title_uses_untitled_fallback() {
    let mut state = ActiveSceneState::default();

    state.set_scene(None, None);
    assert_eq!(
        state.title("Sandbox", None, false),
        "Calyx - Sandbox - Untitled Scene"
    );
}

#[test]
fn active_scene_title_uses_asset_name() {
    let mut state = ActiveSceneState::default();
    let file = PathBuf::from("assets/scene.cxscene");

    state.set_scene(Some("scene".into()), Some(file));
    assert_eq!(
        state.title("Sandbox", None, false),
        "Calyx - Sandbox - scene"
    );
}

#[test]
fn active_scene_title_uses_file_name_fallback() {
    let mut state = ActiveSceneState::default();
    let file = PathBuf::from("assets/scene.cxscene");

    state.set_scene(None, Some(file));
    assert_eq!(
        state.title("Sandbox", None, false),
        "Calyx - Sandbox - scene.cxscene"
    );
}

#[test]
fn active_scene_title_marks_dirty_scene() {
    let mut state = ActiveSceneState::default();

    state.set_scene(Some("scene".into()), None);
    assert_eq!(
        state.title("Sandbox", None, true),
        "Calyx - Sandbox - scene *"
    );
}
