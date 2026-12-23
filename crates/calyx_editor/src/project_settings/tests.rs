use std::path::Path;

use super::project_relative;

#[test]
fn a_file_in_the_project_is_stored_relative_to_it() {
    let root = Path::new("projects").join("tank");
    let scene = root.join("assets").join("scenes").join("main.cxscene");

    assert_eq!(
        project_relative(&root, &scene).to_str(),
        Some("assets/scenes/main.cxscene")
    );
}

#[test]
fn a_file_outside_the_project_keeps_its_path() {
    let icon = Path::new("pictures").join("icon.png");

    assert_eq!(project_relative(Path::new("projects/tank"), &icon), icon);
}
