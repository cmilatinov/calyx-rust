use serde_json::json;

use super::*;

/// The sandbox, whose `Cargo.toml` the metadata below names.
fn project() -> Project {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sandbox");
    Project::load(directory).unwrap()
}

/// The metadata of a workspace whose project has `binaries` besides its
/// library, and where another member has a binary too.
fn metadata(binaries: &[&str]) -> Value {
    let project = project();
    let target = |kind: &str, name: &str| json!({ "kind": [kind], "name": name });
    let mut targets = vec![target("cdylib", "sandbox")];
    targets.extend(binaries.iter().map(|name| target("bin", name)));
    json!({ "packages": [
        {
            "manifest_path": project.root_directory().join("../demos/Cargo.toml"),
            "targets": [target("bin", "demos_game")],
        },
        {
            "manifest_path": project.root_directory().join("Cargo.toml"),
            "targets": targets,
        },
    ] })
}

#[test]
fn the_one_binary_of_the_projects_package_is_the_player() {
    let binary = player_binary(&metadata(&["game"]), &project());

    assert_eq!(binary.as_deref(), Ok("game"));
}

#[test]
fn a_project_without_a_player_is_told_what_to_add() {
    let error = player_binary(&metadata(&[]), &project()).unwrap_err();

    for expected in [
        "[[bin]]",
        "#![windows_subsystem = \"windows\"]",
        "calyx_engine::runtime::run_player(env!(\"CARGO_MANIFEST_DIR\"), sandbox::plugin_main)",
    ] {
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn several_binaries_are_named() {
    let error = player_binary(&metadata(&["game", "map_tool"]), &project()).unwrap_err();

    assert!(error.contains("game, map_tool"), "{error}");
}

#[test]
fn each_icon_changes_the_build_arguments() {
    let folder = std::env::temp_dir().join(format!("calyx-icons-{}", uuid::Uuid::new_v4()));
    let args = |icon: &[u8]| {
        let path = write_icon(&folder, icon).unwrap();
        assert_eq!(fs::read(&path).unwrap(), icon);
        build_args("game", &folder, &path, false)
    };

    let (first, second, first_again) = (args(b"first"), args(b"second"), args(b"first"));

    assert_ne!(first, second);
    assert_eq!(first, first_again);
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn another_platform_builds_for_windows_with_the_same_flags() {
    let args = |is_cross| build_args("game", Path::new("out"), Path::new("a.res"), is_cross);

    let (native, cross) = (args(false), args(true));

    assert_eq!(native[0], "rustc");
    assert_eq!(
        cross[..4],
        ["xwin", "rustc", "--target", "x86_64-pc-windows-msvc"]
    );
    assert_eq!(native[1..], cross[4..]);
}

#[test]
fn missing_tools_for_another_platform_are_named() {
    for cargo in [
        "error: no such command: `xwin`",
        "error[E0463]: can't find crate for `core`\n= note: the `x86_64-pc-windows-msvc` target may \
         not be installed",
    ] {
        let error = explain_missing_tools(cargo.to_owned());

        assert!(error.contains("cargo install cargo-xwin"), "{error}");
        assert!(
            error.contains("rustup target add x86_64-pc-windows-msvc"),
            "{error}"
        );
        assert!(error.ends_with(cargo), "{error}");
    }
    assert_eq!(explain_missing_tools("error[E0425]".into()), "error[E0425]");
}

#[test]
fn a_projects_own_icon_is_explained() {
    let linker = "rust-lld: error: duplicate resource: type ICON (ID 3)/name ID 1/language 1033";

    let error = explain_second_icon(linker.to_owned());

    assert!(error.contains("build.rs"), "{error}");
    assert!(error.ends_with(linker), "{error}");
    assert_eq!(explain_second_icon("error[E0425]".into()), "error[E0425]");
}

#[test]
fn the_executable_is_read_from_cargos_messages() {
    let messages = [
        json!({ "reason": "compiler-artifact", "target": { "name": "sandbox" }, "executable": null }),
        json!({ "reason": "compiler-artifact", "target": { "name": "game" }, "executable": "C:/t/game.exe" }),
        json!({ "reason": "build-finished", "success": true }),
    ]
    .map(|message| message.to_string())
    .join("\n");
    let messages = parse_messages(messages.as_bytes());

    assert_eq!(
        built_executable(&messages, "game"),
        Some(PathBuf::from("C:/t/game.exe"))
    );
    assert_eq!(built_executable(&messages, "other"), None);
}

#[test]
fn steams_dll_is_found_only_when_the_player_links_it() {
    let script = |libraries: &[&str], out: &str| {
        json!({
            "reason": "build-script-executed",
            "linked_libs": libraries,
            "linked_paths": [out],
            "out_dir": out,
        })
    };
    let other = script(&[], "C:/t/build/other/out");
    let steam = script(&["dylib=steam_api64"], "C:/t/build/steamworks-sys/out");

    assert_eq!(built_steam_dll(std::slice::from_ref(&other)), None);
    assert_eq!(
        built_steam_dll(&[other, steam]),
        Some(PathBuf::from(
            "C:/t/build/steamworks-sys/out/steam_api64.dll"
        ))
    );
}
