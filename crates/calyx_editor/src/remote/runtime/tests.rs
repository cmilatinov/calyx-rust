use std::sync::Mutex;

use super::*;
use calyx_engine::profiler;
use calyx_engine::remote::{RemoteConfig, RemoteServer};

/// Remote state backed by a real server on an ephemeral port. Deferred
/// operations need no editor state.
pub(crate) fn test_remote() -> EditorRemote {
    let project_path =
        std::env::temp_dir().join(format!("calyx-remote-test-{}", uuid::Uuid::new_v4()));
    let server = RemoteServer::start(RemoteConfig {
        port: 0,
        discovery_path: project_path.join(".calyx").join("remote.json"),
    })
    .expect("server should bind an ephemeral port");
    EditorRemote::new(RemoteRuntime::new(server))
}

#[test]
fn a_package_answers_with_its_folder_or_the_packagers_error() {
    let folder = PathBuf::from("dist").join("Game-release");
    let data = package_response(Ok(folder.clone())).unwrap();
    assert_eq!(data["path"], folder.display().to_string());

    let (kind, message) = package_response(Err("no startup scene".into())).unwrap_err();
    assert_eq!(kind, ErrorKind::BadRequest);
    assert_eq!(message, "no startup scene");
}

/// Held by each test that changes the profiler's capture, which all of them share.
pub(crate) static CAPTURE: Mutex<()> = Mutex::new(());

#[test]
fn profile_reads_turn_capture_on_for_themselves_and_back_off() {
    let _capture = CAPTURE.lock();
    profiler::set_capture(false);
    let mut remote = test_remote();
    let first = ResponseSlot {
        client: 1,
        request_id: 1,
    };
    let second = ResponseSlot {
        client: 2,
        request_id: 1,
    };
    remote.runtime.read_profile(&first, 10).unwrap();
    remote.runtime.read_profile(&second, 10).unwrap();
    assert!(
        remote.runtime.awaits_frames(),
        "a read needs frames to profile"
    );
    assert!(profiler::capture_requested());
    remote.drop_client(first.client);
    assert!(
        profiler::capture_requested(),
        "the second read still needs capture"
    );
    remote.drop_client(second.client);
    assert!(!profiler::capture_requested());

    profiler::set_capture(true);
    remote.runtime.read_profile(&first, 10).unwrap();
    remote.drop_client(first.client);
    assert!(
        profiler::capture_requested(),
        "a read that found capture on leaves it on"
    );

    profiler::set_capture(false);
    remote.runtime.read_profile(&first, 10).unwrap();
    profiler::set_capture(true);
    profiler::set_capture(false);
    assert!(
        profiler::capture_requested(),
        "a stop leaves capture on for a pending read"
    );
    profiler::set_capture(true);
    remote.drop_client(first.client);
    assert!(
        profiler::capture_requested(),
        "a capture started during a read outlasts the read"
    );
    profiler::set_capture(false);
    assert!(!profiler::capture_requested());
}

#[test]
fn a_profile_read_longer_than_the_history_is_refused() {
    let mut remote = test_remote();
    let slot = ResponseSlot {
        client: 1,
        request_id: 1,
    };
    let frames = profiler::HISTORY_FRAMES as u32 + 1;
    let (kind, message) = remote.runtime.read_profile(&slot, frames).unwrap_err();
    assert_eq!(kind, ErrorKind::BadRequest);
    assert!(message.contains("600"), "{message}");
    assert!(remote.runtime.pending.is_empty());
}
