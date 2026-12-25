//! What changed between two profiles that `profiler read --out` saved.
//!
//! The types here read the fields they need of the engine's `ProfileReport`,
//! since `calyx_ctl` does not depend on the engine.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// Joins the names of a scope and of what it is nested in.
const PATH_SEPARATOR: &str = " / ";

#[derive(Deserialize)]
struct Report {
    frames: u64,
    gpu_frames: u64,
    frame: FrameTime,
    cpu: Time,
    gpu: Option<Time>,
    gpu_timing: GpuTiming,
    threads: Vec<Thread>,
    gpu_passes: Vec<Scope>,
    /// Reports saved before the profiler had counters lack them.
    counters: Option<Vec<Counter>>,
}

#[derive(Deserialize)]
struct Counter {
    name: String,
    avg: f64,
}

#[derive(Deserialize)]
struct Time {
    avg_ms: f64,
}

/// Reports saved before the profiler had percentiles lack them.
#[derive(Deserialize)]
struct FrameTime {
    avg_ms: f64,
    p95_ms: Option<f64>,
    p99_ms: Option<f64>,
}

#[derive(Deserialize)]
struct GpuTiming {
    reason: Option<String>,
}

#[derive(Deserialize)]
struct Thread {
    name: String,
    scopes: Vec<Scope>,
}

#[derive(Deserialize)]
struct Scope {
    name: String,
    avg_ms: f64,
    #[serde(default)]
    children: Vec<Scope>,
}

/// The differences between two profiles, as `profiler compare` prints them.
#[derive(Debug, PartialEq, Serialize)]
pub struct Comparison {
    frames: Sides<u64>,
    gpu_frames: Sides<u64>,
    /// Why GPU timings are missing, when a report says so.
    #[serde(skip_serializing_if = "Sides::is_empty")]
    gpu_timing_reason: Sides<Option<String>>,
    frame_avg_ms: Change,
    frame_p95_ms: Change,
    frame_p99_ms: Change,
    cpu_avg_ms: Change,
    gpu_avg_ms: Change,
    /// `None` unless both reports have GPU timings, as every pass would
    /// otherwise look added or removed.
    gpu_passes_avg_ms: Option<Vec<Entry>>,
    cpu_scopes_avg_ms: Vec<Entry>,
    /// `None` unless both reports have counters.
    counters_avg: Option<Vec<Entry>>,
}

#[derive(Debug, PartialEq, Serialize)]
struct Sides<T> {
    before: T,
    after: T,
}

impl<T> Sides<Option<T>> {
    fn is_empty(&self) -> bool {
        self.before.is_none() && self.after.is_none()
    }
}

/// A value of both reports. There is no change when a report lacks the value.
#[derive(Debug, PartialEq, Serialize)]
struct Change {
    before: Option<f64>,
    after: Option<f64>,
    change: Option<f64>,
}

impl Change {
    fn new(before: Option<f64>, after: Option<f64>) -> Self {
        Self {
            before: before.map(rounded),
            after: after.map(rounded),
            change: before
                .zip(after)
                .map(|(before, after)| rounded(after - before)),
        }
    }
}

/// `value` with four decimals. Adding zero turns a negative zero positive.
fn rounded(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0 + 0.0
}

/// A named value of the reports. It counts as zero in a report that lacks it,
/// as a scope does in a frame it did not run in.
#[derive(Debug, PartialEq, Serialize)]
struct Entry {
    path: String,
    before: f64,
    after: f64,
    change: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<Status>,
}

/// Which report has an entry that the other lacks.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Added,
    Removed,
}

impl Entry {
    fn new(path: String, before: Option<f64>, after: Option<f64>) -> Self {
        let status = match (before, after) {
            (None, _) => Some(Status::Added),
            (_, None) => Some(Status::Removed),
            _ => None,
        };
        let (before, after) = (before.unwrap_or_default(), after.unwrap_or_default());
        Self {
            path,
            before: rounded(before),
            after: rounded(after),
            change: rounded(after - before),
            status,
        }
    }
}

/// Compares the reports saved at `before` and `after`. The error names the
/// file that cannot be read or is not a report.
pub fn compare_files(before: &Path, after: &Path) -> Result<Comparison, String> {
    Ok(compare(&load(before)?, &load(after)?))
}

fn load(path: &Path) -> Result<Report, String> {
    let json = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    serde_json::from_str(&json)
        .map_err(|error| format!("{} is not a saved profile: {error}", path.display()))
}

fn compare(before: &Report, after: &Report) -> Comparison {
    let gpu_avg = |report: &Report| report.gpu.as_ref().map(|gpu| gpu.avg_ms);
    Comparison {
        frames: Sides {
            before: before.frames,
            after: after.frames,
        },
        gpu_frames: Sides {
            before: before.gpu_frames,
            after: after.gpu_frames,
        },
        gpu_timing_reason: Sides {
            before: before.gpu_timing.reason.clone(),
            after: after.gpu_timing.reason.clone(),
        },
        frame_avg_ms: Change::new(Some(before.frame.avg_ms), Some(after.frame.avg_ms)),
        frame_p95_ms: Change::new(before.frame.p95_ms, after.frame.p95_ms),
        frame_p99_ms: Change::new(before.frame.p99_ms, after.frame.p99_ms),
        cpu_avg_ms: Change::new(Some(before.cpu.avg_ms), Some(after.cpu.avg_ms)),
        gpu_avg_ms: Change::new(gpu_avg(before), gpu_avg(after)),
        gpu_passes_avg_ms: (before.gpu.is_some() && after.gpu.is_some())
            .then(|| compare_values(gpu_passes(before), gpu_passes(after))),
        cpu_scopes_avg_ms: compare_values(cpu_scopes(before), cpu_scopes(after)),
        counters_avg: before
            .counters
            .as_deref()
            .zip(after.counters.as_deref())
            .map(|(before, after)| compare_counters(before, after)),
    }
}

/// Matches the values of two reports by their path, largest change first.
fn compare_values(before: Vec<(String, f64)>, mut after: Vec<(String, f64)>) -> Vec<Entry> {
    let mut entries = Vec::new();
    for (path, value) in before {
        let matching = after.iter().position(|(other, _)| *other == path);
        let after = matching.map(|index| after.remove(index).1);
        entries.push(Entry::new(path, Some(value), after));
    }
    let added = after.into_iter();
    entries.extend(added.map(|(path, value)| Entry::new(path, None, Some(value))));
    entries.sort_by(|a, b| b.change.abs().total_cmp(&a.change.abs()));
    entries
}

/// Matches the counters of two reports, largest change first as a share of the larger
/// value, since draw calls and bytes have no common unit.
fn compare_counters(before: &[Counter], after: &[Counter]) -> Vec<Entry> {
    let values = |counters: &[Counter]| {
        let counters = counters.iter();
        counters.map(|it| (it.name.clone(), it.avg)).collect()
    };
    let share = |entry: &Entry| match entry.before.max(entry.after) {
        0.0 => 0.0,
        larger => entry.change.abs() / larger,
    };
    let mut entries = compare_values(values(before), values(after));
    entries.sort_by(|a, b| share(b).total_cmp(&share(a)));
    entries
}

fn cpu_scopes(report: &Report) -> Vec<(String, f64)> {
    let mut values = Vec::new();
    for thread in &report.threads {
        flatten(&thread.name, &thread.scopes, &mut values);
    }
    values
}

fn gpu_passes(report: &Report) -> Vec<(String, f64)> {
    let mut values = Vec::new();
    flatten("", &report.gpu_passes, &mut values);
    values
}

/// Adds the path and average of `scopes` and of all they contain to `values`.
fn flatten(parent: &str, scopes: &[Scope], values: &mut Vec<(String, f64)>) {
    for scope in scopes {
        let path = match parent {
            "" => scope.name.clone(),
            _ => format!("{parent}{PATH_SEPARATOR}{}", scope.name),
        };
        values.push((path.clone(), scope.avg_ms));
        flatten(&path, &scope.children, values);
    }
}

#[cfg(test)]
mod tests;
