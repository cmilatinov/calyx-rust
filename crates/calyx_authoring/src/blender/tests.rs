use super::*;

#[test]
fn tail_cuts_at_a_character_boundary() {
    let text = format!("{}{}", "é".repeat(2001), "end");
    let cut = tail(&text);
    assert!(cut.len() <= 4000);
    assert!(cut.ends_with("end"));
}

#[test]
fn a_missing_blender_is_an_error() {
    let work = std::env::temp_dir().join("calyx_authoring_missing_blender");
    let script = Script {
        file_name: "script.py",
        source: "",
        done: "done ",
    };
    let err = run(Path::new("no-such-blender"), &work, &script, "{}", 1).unwrap_err();
    assert!(err.starts_with("cannot run Blender"), "{err}");
}
