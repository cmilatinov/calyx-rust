use std::path::Path;

use super::{lines, project_relative};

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

#[test]
fn extra_assets_are_one_per_line_and_keep_a_line_being_typed() {
    assert!(lines("").is_empty());
    for text in ["cards/", "cards/\n", "cards/\n\nmodels/die"] {
        assert_eq!(lines(text).join("\n"), text);
    }
    assert_eq!(lines("cards/\nmodels/die"), ["cards/", "models/die"]);
}
