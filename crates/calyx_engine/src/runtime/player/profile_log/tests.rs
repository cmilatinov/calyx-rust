use super::{profile_file, ProfileLog};
use crate::profiler;
use std::ffi::OsStr;
use std::path::PathBuf;

#[test]
fn a_value_names_a_file_unless_it_only_turns_profiling_on() {
    assert_eq!(profile_file(OsStr::new("1")), None);
    assert_eq!(profile_file(OsStr::new("")), None);
    assert_eq!(
        profile_file(OsStr::new("logs/profile.jsonl")),
        Some(PathBuf::from("logs/profile.jsonl"))
    );
}

#[test]
fn a_player_that_ends_leaves_its_last_profile_complete() {
    let _capture = profiler::CAPTURE.lock();
    let name = format!("calyx-profile-log-{}.jsonl", std::process::id());
    let path = std::env::temp_dir().join(name);
    let mut log = ProfileLog::new(Some(path.clone()));
    while log.writer.is_none() {
        profiler::new_frame();
        log.frame();
    }
    drop(log);
    // Ends the capture for the tests that follow.
    profiler::new_frame();

    let written = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let report = written.strip_suffix('\n').unwrap();
    let report: serde_json::Value = serde_json::from_str(report).unwrap();
    assert!(report["frames"].as_u64().unwrap() > 0, "{written}");
}
