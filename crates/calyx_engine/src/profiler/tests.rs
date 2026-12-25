use super::*;

/// Held by each test that runs profiled frames or changes capture, which all
/// of them share.
pub(crate) static CAPTURE: Mutex<()> = Mutex::new(());

fn scope(name: &str, ms: u64, children: Vec<ScopeSample>) -> ScopeSample {
    ScopeSample::new(name, ms * 1_000_000, children)
}

fn frame(
    index: u64,
    frame_ms: u64,
    scopes: Vec<ScopeSample>,
    gpu: Option<Vec<ScopeSample>>,
) -> FrameSample {
    FrameSample {
        index,
        frame_ns: frame_ms * 1_000_000,
        main_thread: "main".to_owned(),
        threads: vec![ThreadSample {
            name: "main".to_owned(),
            scopes,
        }],
        gpu,
        loads_scene: false,
        counters: None,
    }
}

fn index_and_ms(frames: &[&FrameSample]) -> Vec<(u64, u64)> {
    let frames = frames.iter();
    frames
        .map(|frame| (frame.index, frame.frame_ns / 1_000_000))
        .collect()
}

fn find<'a>(scopes: &'a [ScopeStats], name: &str) -> &'a ScopeStats {
    scopes
        .iter()
        .find(|scope| scope.name == name)
        .unwrap_or_else(|| panic!("no scope {name} in {scopes:?}"))
}

#[test]
fn merging_siblings_adds_their_times_calls_and_children() {
    let mut siblings = Vec::new();
    ScopeSample::merge_into(
        &mut siblings,
        scope("Hook", 2, vec![scope("Physics", 1, Vec::new())]),
    );
    ScopeSample::merge_into(&mut siblings, scope("Other", 5, Vec::new()));
    ScopeSample::merge_into(
        &mut siblings,
        scope(
            "Hook",
            3,
            vec![
                scope("Physics", 1, Vec::new()),
                scope("Mesh", 1, Vec::new()),
            ],
        ),
    );
    assert_eq!(siblings.len(), 2);
    let hook = &siblings[0];
    assert_eq!((hook.ns, hook.calls), (5_000_000, 2));
    let children: Vec<(&str, u64, u32)> = hook
        .children
        .iter()
        .map(|child| (child.name.as_str(), child.ns, child.calls))
        .collect();
    assert_eq!(
        children,
        [("Physics", 2_000_000, 2), ("Mesh", 1_000_000, 1)]
    );
}

#[test]
fn a_window_averages_and_maximises_each_nested_scope_counting_absent_frames_as_zero() {
    let frames = [
        frame(
            0,
            16,
            vec![scope(
                "Update",
                10,
                vec![
                    scope("Physics", 4, Vec::new()),
                    scope("Hooks", 6, Vec::new()),
                ],
            )],
            Some(vec![scope("Shadows", 2, Vec::new())]),
        ),
        frame(
            1,
            20,
            vec![scope("Update", 14, vec![scope("Hooks", 14, Vec::new())])],
            None,
        ),
    ];
    let window: Vec<&FrameSample> = frames.iter().collect();
    let report = ProfileReport::from_frames(&window, GpuTimingStatus::default());

    assert_eq!(
        (report.first_frame, report.frames, report.gpu_frames),
        (0, 2, 1)
    );
    assert_eq!(report.frame.time.avg_ms, 18.0);
    assert_eq!(report.frame.time.max_ms, 20.0);
    assert_eq!(report.frame.time.last_ms, 20.0);
    assert_eq!(report.cpu.avg_ms, 12.0);
    assert_eq!(report.cpu.max_ms, 14.0);
    let gpu = report.gpu.expect("one frame has GPU timings");
    assert_eq!((gpu.avg_ms, gpu.max_ms), (2.0, 2.0));

    assert_eq!(report.threads.len(), 1);
    let update = find(&report.threads[0].scopes, "Update");
    assert_eq!((update.time.avg_ms, update.time.max_ms), (12.0, 14.0));
    assert_eq!(update.calls, 1.0);
    let physics = find(&update.children, "Physics");
    assert_eq!(
        (
            physics.time.avg_ms,
            physics.time.max_ms,
            physics.time.last_ms
        ),
        (2.0, 4.0, 0.0),
        "the frame without physics counts as zero"
    );
    assert_eq!(physics.calls, 0.5);
    let hooks = find(&update.children, "Hooks");
    assert_eq!((hooks.time.avg_ms, hooks.time.max_ms), (10.0, 14.0));
    assert_eq!(find(&report.gpu_passes, "Shadows").time.avg_ms, 2.0);
}

#[test]
fn percentiles_are_frame_times_that_so_many_frames_stay_within() {
    let percentiles = |times: &[u64]| {
        let frames: Vec<_> = times.iter().map(|&ms| frame(0, ms, vec![], None)).collect();
        let window: Vec<&FrameSample> = frames.iter().collect();
        let report = ProfileReport::from_frames(&window, GpuTimingStatus::default());
        (report.frame.p95_ms, report.frame.p99_ms)
    };
    // The order of the frames does not matter.
    let mut times: Vec<u64> = (1..=200).collect();
    times.reverse();
    assert_eq!(percentiles(&times), (190.0, 198.0));
    assert_eq!(percentiles(&[7, 5, 6]), (7.0, 7.0));
    assert_eq!(percentiles(&[4]), (4.0, 4.0));
    assert_eq!(percentiles(&[]), (0.0, 0.0));
}

#[test]
fn a_report_averages_each_counter_over_the_frames_that_have_it() {
    let counters = |objects, draw_calls: Option<u32>| {
        let render = draw_calls.map(|draw_calls| RenderCounts {
            draw_calls,
            ..Default::default()
        });
        Some(FrameCounters {
            render,
            objects,
            ..Default::default()
        })
    };
    let recorded = [
        counters(4, Some(100)),
        None,
        counters(9, Some(50)),
        counters(5, None),
    ];
    let frames = recorded.map(|counters| FrameSample {
        counters,
        ..frame(0, 10, vec![], None)
    });
    let window: Vec<&FrameSample> = frames.iter().collect();
    let json = |window| {
        let report = ProfileReport::from_frames(window, GpuTimingStatus::default());
        serde_json::to_value(report).unwrap()["counters"].clone()
    };
    let all = json(&window);
    let names: Vec<&str> = all
        .as_array()
        .unwrap()
        .iter()
        .map(|counter| counter["name"].as_str().unwrap())
        .collect();
    let expected = [
        "Draw calls",
        "Triangles",
        "Instances",
        "Static batches drawn",
        "Static batches culled",
        "Shadow lights",
        "Objects",
        "Rigid bodies",
        "Colliders",
        "Live particles",
    ];
    assert_eq!(names, expected, "no frame knows the GPU memory");
    let draws = serde_json::json!({"name": "Draw calls", "avg": 75.0, "max": 100, "last": 50});
    assert_eq!(all[0], draws);
    let objects = serde_json::json!({"name": "Objects", "avg": 6.0, "max": 9, "last": 5});
    assert_eq!(all[6], objects);

    let without_a_view = json(&window[3..]);
    assert_eq!(without_a_view[0]["name"], "Objects");
    assert_eq!(json(&window[1..2]), serde_json::json!([]));
}

#[test]
fn a_report_has_its_ten_slowest_frames_without_those_that_load_a_scene() {
    let mut frames: Vec<_> = (0..14)
        .map(|index| frame(index, 10 + index % 7, vec![], None))
        .collect();
    frames[3] = frame(
        3,
        50,
        vec![scope("Update", 40, vec![scope("Physics", 30, vec![])])],
        Some(vec![scope("Shadows", 6, vec![])]),
    );
    frames[5].frame_ns = 900_000_000;
    frames[5].loads_scene = true;
    let window: Vec<&FrameSample> = frames.iter().collect();
    let report = ProfileReport::from_frames(&window, GpuTimingStatus::default());

    let slowest: Vec<u64> = report.slowest.iter().map(|frame| frame.index).collect();
    // Of two that took equally long the older one is first.
    assert_eq!(slowest, [3, 6, 13, 12, 4, 11, 10, 2, 9, 1]);
    assert_eq!(report.frame.time.max_ms, 900.0, "the load still counts");

    let json = serde_json::to_value(&report).unwrap();
    let expected = serde_json::json!({
        "index": 3,
        "frame_ms": 50.0,
        "cpu_ms": 40.0,
        "gpu_ms": 6.0,
        "threads": [{
            "name": "main",
            "scopes": [{
                "name": "Update",
                "ms": 40.0,
                "calls": 1,
                "children": [{"name": "Physics", "ms": 30.0, "calls": 1}],
            }],
        }],
        "gpu_passes": [{"name": "Shadows", "ms": 6.0, "calls": 1}],
    });
    assert_eq!(json["slowest"][0], expected);
    assert!(json["slowest"][1].get("gpu_ms").is_none());
}

#[test]
fn the_slowest_frames_stay_after_they_leave_the_history() {
    let mut history = History::default();
    let slow = |index: u64| 20 + index;
    for index in 0..12 {
        history.push(frame(index, slow(index), vec![], None));
        // The timings arrive two frames later.
        if index >= 2 {
            let passes = vec![scope("Shadows", index - 2, vec![])];
            history.set_gpu(index - 2, passes);
        }
    }
    let mut load = frame(12, 900, vec![], None);
    load.loads_scene = true;
    history.push(load);
    let kept: Vec<(u64, u64)> = (2..12).rev().map(|index| (index, slow(index))).collect();
    assert_eq!(index_and_ms(&history.slowest()), kept);

    let length = (HISTORY_FRAMES + GPU_DEADLINE_FRAMES) as u64;
    for index in 13..13 + length + 5 {
        history.push(frame(index, 10, vec![], None));
    }
    assert_eq!(history.latest().len() as u64, length);
    assert!(history.latest()[0].index > 12);
    let slowest = history.slowest();
    assert_eq!(index_and_ms(&slowest), kept);
    assert_eq!(slowest[2].gpu_ns(), Some(9_000_000));

    // A new slow frame takes its place among the kept ones.
    history.push(frame(9000, 25, vec![], None));
    let slowest = index_and_ms(&history.slowest());
    assert_eq!(slowest[6..], [(5, 25), (9000, 25), (4, 24), (3, 23)]);
}

#[test]
fn a_reset_forgets_the_slowest_frames_and_looks_from_then_on() {
    let mut history = History::default();
    let length = (HISTORY_FRAMES + GPU_DEADLINE_FRAMES) as u64;
    for index in 0..length + 10 {
        history.push(frame(index, 30, vec![], None));
    }
    let first = length + 10;
    history.reset_slowest(first);
    assert!(history.slowest().is_empty());
    history.push(frame(first, 12, vec![], None));
    assert_eq!(index_and_ms(&history.slowest()), [(first, 12)]);

    // The frames from before the reset leave the history without coming back.
    for index in first + 1..first + length + 1 {
        history.push(frame(index, 11, vec![], None));
    }
    let slowest = index_and_ms(&history.slowest());
    assert_eq!(slowest.len(), SLOWEST_FRAMES);
    assert_eq!(slowest[..2], [(first, 12), (first + 1, 11)]);
}

#[test]
fn a_report_serializes_its_scope_tree_to_json() {
    let frames = [frame(
        7,
        16,
        vec![scope("Update", 3, vec![scope("Physics", 1, Vec::new())])],
        None,
    )];
    let window: Vec<&FrameSample> = frames.iter().collect();
    let status = GpuTimingStatus {
        available: false,
        reason: Some("no timestamps".to_owned()),
    };
    let json = serde_json::to_value(ProfileReport::from_frames(&window, status)).unwrap();
    assert_eq!(json["first_frame"], 7);
    let time = serde_json::json!({
        "avg_ms": 16.0, "max_ms": 16.0, "last_ms": 16.0, "p95_ms": 16.0, "p99_ms": 16.0
    });
    assert_eq!(json["frame"], time);
    assert!(json["cpu"].get("p95_ms").is_none(), "only the frame time");
    assert_eq!(json["gpu_timing"]["available"], false);
    assert_eq!(json["gpu_timing"]["reason"], "no timestamps");
    assert!(json.get("gpu").is_none(), "no frame has GPU timings");
    let update = &json["threads"][0]["scopes"][0];
    assert_eq!(update["name"], "Update");
    assert_eq!(update["avg_ms"], 3.0);
    assert_eq!(update["children"][0]["name"], "Physics");
    assert_eq!(update["children"][0]["max_ms"], 1.0);
}

#[test]
fn captured_scopes_nest_per_thread_and_reach_the_history() {
    let _capture = CAPTURE.lock();
    set_capture(true);
    new_frame();
    assert!(is_capturing());
    let first = first_captured_frame();
    {
        profile_scope!("profiler_test_outer");
        for _ in 0..2 {
            profile_scope!("profiler_test_inner");
            std::hint::black_box(());
        }
    }
    std::thread::Builder::new()
        .name("profiler_test_worker".to_owned())
        .spawn(|| {
            profile_scope!("profiler_test_work", "item");
        })
        .unwrap()
        .join()
        .unwrap();
    new_frame();
    set_capture(false);
    new_frame();
    assert!(!is_capturing());

    let RangeReport::Ready { report, complete } = report_range(first, 1) else {
        panic!("the captured frame is in the history");
    };
    assert!(complete, "no GPU timing is installed in unit tests");
    assert!(!report.gpu_timing.available);
    let this_thread = std::thread::current().name().unwrap().to_owned();
    let thread = report
        .threads
        .iter()
        .find(|thread| thread.name == this_thread)
        .expect("the test thread's scopes");
    let outer = find(&thread.scopes, "profiler_test_outer");
    assert_eq!(outer.calls, 1.0);
    let inner = find(&outer.children, "profiler_test_inner");
    assert_eq!(inner.calls, 2.0);
    assert!(inner.time.avg_ms <= outer.time.avg_ms);
    let worker = report
        .threads
        .iter()
        .find(|thread| thread.name == "profiler_test_worker")
        .expect("the worker thread's scopes");
    assert_eq!(worker.scopes[0].name, "profiler_test_work (item)");

    // Capture went off at the end of the next frame, so the one after it
    // is never recorded.
    assert!(matches!(report_range(first + 2, 1), RangeReport::Pending));
}

#[test]
fn a_new_recording_and_a_reset_start_the_slowest_frames_anew() {
    let _capture = CAPTURE.lock();
    let slowest = || -> Vec<u64> {
        let mut frames: Vec<u64> = slowest_frames().iter().map(|frame| frame.index).collect();
        frames.sort_unstable();
        frames
    };
    let request = request_capture();
    new_frame();
    let first = first_captured_frame();
    mark_scene_load();
    for _ in 0..3 {
        new_frame();
    }
    assert_eq!(slowest(), [first + 1, first + 2], "the first one loads");
    reset_slowest_frames();
    new_frame();
    assert_eq!(slowest(), [first + 3]);
    drop(request);
    new_frame();
    assert_eq!(slowest(), [first + 3, first + 4], "they stay");

    let request = request_capture();
    new_frame();
    assert!(slowest().is_empty());
    drop(request);
    new_frame();
}

/// The GPU's timings arrive a few frames late, and the longest report must
/// not lose its first frame to them.
#[test]
fn the_longest_report_outlasts_the_wait_for_the_gpu() {
    let _capture = CAPTURE.lock();
    let request = request_capture();
    new_frame();
    let first = first_captured_frame();
    for _ in 0..HISTORY_FRAMES + GPU_DEADLINE_FRAMES {
        new_frame();
    }
    let RangeReport::Ready { report, .. } = report_range(first, HISTORY_FRAMES) else {
        panic!("every frame of the report is still in the history");
    };
    assert_eq!(report.frames, HISTORY_FRAMES);
    drop(request);
    new_frame();
}
