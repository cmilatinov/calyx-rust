use std::path::PathBuf;

use serde_json::{json, Value};

use super::*;

/// Saves `before` and `after` in a folder named after the test and compares
/// them.
fn compared(test: &str, before: &Value, after: &Value) -> Value {
    let folder = folder(test);
    let paths = [folder.join("before.json"), folder.join("after.json")];
    std::fs::write(&paths[0], before.to_string()).unwrap();
    std::fs::write(&paths[1], after.to_string()).unwrap();
    let comparison = compare_files(&paths[0], &paths[1]);
    std::fs::remove_dir_all(&folder).unwrap();
    serde_json::to_value(comparison.unwrap()).unwrap()
}

fn folder(test: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("calyx-ctl-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn scope(name: &str, avg_ms: f64, children: Value) -> Value {
    json!({
        "name": name, "avg_ms": avg_ms, "max_ms": 50.0, "last_ms": 1.0, "calls": 1.0,
        "children": children,
    })
}

fn before() -> Value {
    json!({
        "first_frame": 10, "frames": 300, "gpu_frames": 298,
        "frame": {
            "avg_ms": 8.0, "max_ms": 20.0, "last_ms": 8.0, "p95_ms": 9.0, "p99_ms": 12.0,
        },
        "cpu": { "avg_ms": 3.0, "max_ms": 5.0, "last_ms": 3.0 },
        "gpu": { "avg_ms": 7.0, "max_ms": 9.0, "last_ms": 7.0 },
        "gpu_timing": { "available": true },
        "threads": [
            { "name": "main", "scopes": [
                scope("Update", 2.0, json!([
                    scope("Physics", 0.5, json!([])),
                    scope("Audio", 0.25, json!([])),
                ])),
                scope("Render", 1.0, json!([scope("Physics", 0.125, json!([]))])),
            ] },
        ],
        "gpu_passes": [
            scope("Game", 6.0, json!([scope("Shadows", 2.0, json!([]))])),
            scope("UI", 1.0, json!([])),
        ],
        "slowest": [],
    })
}

fn after() -> Value {
    json!({
        "first_frame": 700, "frames": 300, "gpu_frames": 300,
        "frame": {
            "avg_ms": 6.5, "max_ms": 30.0, "last_ms": 8.0, "p95_ms": 9.5, "p99_ms": 12.0,
        },
        "cpu": { "avg_ms": 3.25, "max_ms": 5.0, "last_ms": 3.0 },
        "gpu": { "avg_ms": 5.1, "max_ms": 9.0, "last_ms": 7.0 },
        "gpu_timing": { "available": true },
        "threads": [
            { "name": "main", "scopes": [
                scope("Render", 1.0, json!([scope("Physics", 0.25, json!([]))])),
                scope("Update", 2.25, json!([
                    scope("Physics", 1.0, json!([])),
                    scope("Scripts", 0.0625, json!([])),
                ])),
            ] },
        ],
        "gpu_passes": [
            scope("Game", 4.0, json!([])),
            scope("UI", 1.1, json!([])),
        ],
        "slowest": [],
    })
}

#[test]
fn a_comparison_has_each_time_before_and_after_with_the_largest_changes_first() {
    assert_eq!(
        compared("changes", &before(), &after()),
        json!({
            "frames": { "before": 300, "after": 300 },
            "gpu_frames": { "before": 298, "after": 300 },
            "frame_avg_ms": { "before": 8.0, "after": 6.5, "change": -1.5 },
            "frame_p95_ms": { "before": 9.0, "after": 9.5, "change": 0.5 },
            "frame_p99_ms": { "before": 12.0, "after": 12.0, "change": 0.0 },
            "cpu_avg_ms": { "before": 3.0, "after": 3.25, "change": 0.25 },
            "gpu_avg_ms": { "before": 7.0, "after": 5.1, "change": -1.9 },
            "gpu_passes_avg_ms": [
                { "path": "Game", "before": 6.0, "after": 4.0, "change": -2.0 },
                {
                    "path": "Game / Shadows", "before": 2.0, "after": 0.0, "change": -2.0,
                    "status": "removed",
                },
                { "path": "UI", "before": 1.0, "after": 1.1, "change": 0.1 },
            ],
            "cpu_scopes_avg_ms": [
                { "path": "main / Update / Physics", "before": 0.5, "after": 1.0, "change": 0.5 },
                { "path": "main / Update", "before": 2.0, "after": 2.25, "change": 0.25 },
                {
                    "path": "main / Update / Audio", "before": 0.25, "after": 0.0,
                    "change": -0.25, "status": "removed",
                },
                {
                    "path": "main / Render / Physics", "before": 0.125, "after": 0.25,
                    "change": 0.125,
                },
                {
                    "path": "main / Update / Scripts", "before": 0.0, "after": 0.0625,
                    "change": 0.0625, "status": "added",
                },
                { "path": "main / Render", "before": 1.0, "after": 1.0, "change": 0.0 },
            ],
            "counters_avg": null,
        })
    );
}

#[test]
fn a_report_without_gpu_timings_gives_no_gpu_differences() {
    let mut after = after();
    after.as_object_mut().unwrap().remove("gpu");
    after["gpu_frames"] = json!(0);
    after["gpu_passes"] = json!([]);
    after["gpu_timing"] = json!({ "available": false, "reason": "no timestamps" });
    let comparison = compared("no-gpu", &before(), &after);
    assert_eq!(
        comparison["gpu_avg_ms"],
        json!({ "before": 7.0, "after": null, "change": null })
    );
    assert_eq!(comparison["gpu_passes_avg_ms"], Value::Null);
    assert_eq!(
        comparison["gpu_timing_reason"],
        json!({ "before": null, "after": "no timestamps" })
    );
}

#[test]
fn a_report_without_percentiles_gives_no_percentile_differences() {
    let mut before = before();
    let frame = before["frame"].as_object_mut().unwrap();
    frame.remove("p95_ms");
    frame.remove("p99_ms");
    let comparison = compared("no-percentiles", &before, &after());
    assert_eq!(
        comparison["frame_p95_ms"],
        json!({ "before": null, "after": 9.5, "change": null })
    );
    assert_eq!(comparison["frame_avg_ms"]["change"], json!(-1.5));
}

#[test]
fn counters_are_compared_by_their_share_when_both_reports_have_them() {
    let counter = |name: &str, avg: f64| json!({ "name": name, "avg": avg, "max": 1, "last": 1 });
    let with = |mut report: Value, counters: Value| {
        report["counters"] = counters;
        report
    };
    let before_counters = json!([
        counter("Draw calls", 400.0),
        counter("Shadow lights", 1.0),
        counter("Texture bytes", 500_000_000.0),
        counter("Objects", 1_000.0),
        counter("Rigid bodies", 0.0),
    ]);
    let after_counters = json!([
        counter("Draw calls", 100.0),
        counter("Texture bytes", 450_000_000.0),
        counter("Objects", 1_000.0),
        counter("Rigid bodies", 0.0),
    ]);
    let before = with(before(), before_counters);
    let comparison = compared("counters", &before, &with(after(), after_counters));
    assert_eq!(
        comparison["counters_avg"],
        json!([
            {
                "path": "Shadow lights", "before": 1.0, "after": 0.0, "change": -1.0,
                "status": "removed",
            },
            { "path": "Draw calls", "before": 400.0, "after": 100.0, "change": -300.0 },
            {
                "path": "Texture bytes", "before": 500_000_000.0, "after": 450_000_000.0,
                "change": -50_000_000.0,
            },
            { "path": "Objects", "before": 1_000.0, "after": 1_000.0, "change": 0.0 },
            { "path": "Rigid bodies", "before": 0.0, "after": 0.0, "change": 0.0 },
        ])
    );

    let older = compared("no-counters", &self::before(), &before);
    assert_eq!(older["counters_avg"], Value::Null);
}

#[test]
fn a_file_that_is_missing_or_not_a_report_is_named_in_the_error() {
    let folder = folder("bad-files");
    let good = folder.join("good.json");
    let missing = folder.join("missing.json");
    let other = folder.join("other.json");
    let text = folder.join("text.json");
    std::fs::write(&good, before().to_string()).unwrap();
    std::fs::write(&other, r#"{ "status": "ok" }"#).unwrap();
    std::fs::write(&text, "not JSON").unwrap();
    let errors = [&missing, &other, &text].map(|bad| {
        let errors = [compare_files(bad, &good), compare_files(&good, bad)];
        (bad, errors.map(Result::unwrap_err))
    });
    std::fs::remove_dir_all(&folder).unwrap();
    for (bad, errors) in errors {
        for error in errors {
            assert!(error.contains(&bad.display().to_string()), "{error}");
        }
    }
}
