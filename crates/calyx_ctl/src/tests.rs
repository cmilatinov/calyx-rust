use super::*;
use calyx_remote_protocol::{
    CaptureTarget, CoordSpace, PickTarget, PointerButtonSpec, SceneView, UnsavedSceneAnswer,
};

fn command(args: &[&str]) -> Command {
    let cli = Cli::try_parse_from(std::iter::once("calyx_ctl").chain(args.iter().copied()))
        .expect("arguments should parse");
    build_command(&cli.action, Duration::from_secs(1))
        .expect("command should build")
        .0
}

#[test]
fn prefab_instantiate_passes_the_parent_and_local_transform() {
    assert_eq!(
        command(&[
            "prefab",
            "instantiate",
            "crate.cxprefab",
            "--parent",
            "House",
            "--position",
            "1",
            "-2",
            "3",
            "--rotation",
            "0",
            "90",
            "0",
            "--scale",
            "2",
            "2",
            "2",
        ]),
        Command::InstantiatePrefab {
            path: PathBuf::from("crate.cxprefab"),
            parent: Some("House".into()),
            position: Some([1.0, -2.0, 3.0]),
            rotation_euler_deg: Some([0.0, 90.0, 0.0]),
            scale: Some([2.0, 2.0, 2.0]),
        }
    );
    assert_eq!(
        command(&["prefab", "instantiate", "crate.cxprefab"]),
        Command::InstantiatePrefab {
            path: PathBuf::from("crate.cxprefab"),
            parent: None,
            position: None,
            rotation_euler_deg: None,
            scale: None,
        }
    );
}

#[test]
fn object_parent_moves_under_a_parent_or_to_the_root() {
    assert_eq!(
        command(&["object", "parent", "Roof", "House"]),
        Command::SetParent {
            object: "Roof".into(),
            parent: Some("House".into()),
        }
    );
    assert_eq!(
        command(&["object", "parent", "Roof", "--root"]),
        Command::SetParent {
            object: "Roof".into(),
            parent: None,
        }
    );
}

#[test]
fn screenshot_passes_a_requested_size() {
    assert_eq!(
        command(&[
            "screenshot",
            "--target",
            "game",
            "--size",
            "1920x1080",
            "--out",
            "shot.png"
        ]),
        Command::Screenshot {
            target: CaptureTarget::Game,
            path: PathBuf::from("shot.png"),
            size: Some([1920, 1080]),
        }
    );
    assert_eq!(
        command(&["screenshot", "--target", "game", "--out", "shot.png"]),
        Command::Screenshot {
            target: CaptureTarget::Game,
            path: PathBuf::from("shot.png"),
            size: None,
        }
    );
}

/// Zero and oversized sizes parse; the editor refuses them with
/// `bad_request`, since only it knows the sizes it can render at.
#[test]
fn screenshot_size_must_be_width_x_height() {
    assert_eq!(parse_size("1920x1080"), Ok([1920, 1080]));
    assert_eq!(parse_size("640X480"), Ok([640, 480]));
    assert_eq!(parse_size("0x0"), Ok([0, 0]));
    for value in [
        "1920",
        "1920x",
        "x1080",
        "1920x1080x2",
        "-1x5",
        "wide x tall",
        "",
    ] {
        assert!(parse_size(value).is_err(), "{value:?}");
    }
    assert!(Cli::try_parse_from([
        "calyx_ctl",
        "screenshot",
        "--target",
        "game",
        "--size",
        "1920",
        "--out",
        "shot.png",
    ])
    .is_err());
}

/// Leaving the parent out by mistake must not move the object to the
/// root, so the root is asked for by name.
#[test]
fn object_parent_needs_a_parent_or_root() {
    for args in [
        &["calyx_ctl", "object", "parent", "Roof"][..],
        &["calyx_ctl", "object", "parent", "Roof", "House", "--root"][..],
    ] {
        assert!(Cli::try_parse_from(args).is_err(), "{args:?}");
    }
}

/// The value enums become the protocol's own.
#[test]
fn value_enums_parse_into_the_protocol_types() {
    assert_eq!(
        command(&["pick", "0.5", "0.25", "--space", "game", "--target", "game"]),
        Command::Pick {
            x: 0.5,
            y: 0.25,
            space: CoordSpace::Game,
            target: PickTarget::Game,
        }
    );
    assert_eq!(
        command(&["view", "emissive"]),
        Command::SetSceneView {
            view: SceneView::Emissive,
        }
    );
    assert_eq!(
        command(&["asset", "open", "a.cxscene", "--unsaved", "discard"]),
        Command::OpenAsset {
            path: PathBuf::from("a.cxscene"),
            unsaved_scene: Some(UnsavedSceneAnswer::Discard),
        }
    );
    assert_eq!(
        command(&["input", "click", "1", "2", "--button", "middle"]),
        Command::InjectInput {
            events: vec![InputEventSpec::Click {
                x: 1.0,
                y: 2.0,
                button: PointerButtonSpec::Middle,
                space: CoordSpace::Game,
            }],
        }
    );
    assert_eq!(
        command(&["screenshot", "--target", "viewport", "--out", "shot.png"]),
        Command::Screenshot {
            target: CaptureTarget::Viewport,
            path: PathBuf::from("shot.png"),
            size: None,
        }
    );
}

/// A response is read as its command's type: one that does not match is
/// an error, and engine values pass as they are.
#[test]
fn responses_are_read_as_their_command_type() {
    let create = Command::CreateObject {
        name: "Crate".into(),
        parent: None,
    };
    assert!(read_response(&create, &serde_json::json!({ "id": "o" })).is_ok());
    assert!(read_response(&create, &serde_json::json!({ "uuid": "o" })).is_err());
    assert!(read_response(&Command::Ping, &serde_json::Value::Null).is_ok());
    assert!(read_response(&Command::Ping, &serde_json::json!({})).is_err());
    assert!(read_response(&Command::SavePrefab, &serde_json::Value::Null).is_ok());
    let component = Command::GetComponent {
        object: "Crate".into(),
        component: "ComponentPointLight".into(),
    };
    assert!(read_response(&component, &serde_json::json!({ "radius": 10.0 })).is_ok());
}

#[test]
fn only_a_headless_launch_starts_a_host_without_a_window() {
    let options = launch::LaunchOptions {
        port: 7,
        release: false,
        skip_build: true,
        headless: false,
    };
    let variables = |headless| {
        let mut run = std::process::Command::new("game");
        launch::set_environment(
            &mut run,
            launch::LaunchOptions {
                headless,
                ..options
            },
        );
        let variable = |name: &str| {
            let mut variables = run.get_envs();
            variables.find_map(|(key, value)| (key == name).then(|| value?.to_str()).flatten())
        };
        ["CALYX_REMOTE_PORT", "CALYX_HEADLESS"].map(|name| variable(name).map(str::to_owned))
    };
    assert_eq!(variables(true), [Some("7".into()), Some("1".into())]);
    assert_eq!(variables(false), [Some("7".into()), None]);
}

/// Commands go to a headless editor only when asked, and to the player
/// whether it is headless or not.
#[test]
fn the_options_choose_the_host_and_whether_it_has_a_window() {
    for (args, host, headless) in [
        (&["launch"][..], RemoteHost::Editor, false),
        (&["info"], RemoteHost::Editor, false),
        (&["--headless", "launch"], RemoteHost::HeadlessEditor, true),
        (&["launch", "--headless"], RemoteHost::HeadlessEditor, true),
        (&["info", "--headless"], RemoteHost::HeadlessEditor, true),
        (&["--player", "info"], RemoteHost::Player, false),
        (
            &["launch", "--headless", "--player"],
            RemoteHost::Player,
            true,
        ),
        (
            &["--player", "launch", "--headless"],
            RemoteHost::Player,
            true,
        ),
        (
            &["--headless", "--player", "info"],
            RemoteHost::Player,
            true,
        ),
    ] {
        let cli = Cli::try_parse_from(std::iter::once("calyx_ctl").chain(args.iter().copied()))
            .expect("arguments should parse");
        assert_eq!((cli.host(), cli.headless), (host, headless), "{args:?}");
    }
}

#[test]
fn a_saved_profile_is_the_report_alone() {
    let folder = std::env::temp_dir().join(format!("calyx-ctl-profile-{}", std::process::id()));
    let path = folder.join("profiles").join("before.json");
    let report = serde_json::json!({ "frames": 120, "frame": { "avg_ms": 8.5 } });
    save_report(&path, &report).unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved, report);
}
