//! The `doctor` command: lists the tools and models, and installs what is
//! missing once the developer approves the downloads.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::Path;
use std::process::Command;

use crate::catalog::{Catalog, Check, FileState, RemoteFile, Tool};
use crate::hash;

/// Lists every tool of `catalog` and its state in `root`. Downloads the
/// missing and damaged files only when the next line of `input` is `yes`,
/// and refuses a download whose hash differs from the recorded one.
///
/// A tool that is only for some work is left as it is unless `with` names that work.
///
/// Fails when a tool is not installed at the end.
pub fn doctor(
    catalog: &Catalog,
    root: &Path,
    with: &[String],
    input: &mut dyn BufRead,
    out: &mut dyn Write,
) -> Result<(), String> {
    let mut say = |text: String| writeln!(out, "{text}").map_err(|err| err.to_string());
    let work = |tool: &Tool| tool.only_for.clone();
    if let Some(unknown) = with.iter().find(|word| {
        !catalog
            .tools
            .iter()
            .any(|tool| work(tool).as_ref() == Some(word))
    }) {
        return Err(format!("no tool is only for {unknown}"));
    }
    let is_wanted = |tool: &&Tool| work(tool).is_none_or(|work| with.contains(&work));
    say(format!("Checking the files in {}", root.display()))?;
    // Two tools may take files from the same download.
    let mut downloads: BTreeMap<&str, &RemoteFile> = BTreeMap::new();
    let mut sizes: BTreeMap<&str, u64> = BTreeMap::new();
    for tool in &catalog.tools {
        let mut damaged = false;
        let mut missing = false;
        let wanted = is_wanted(&tool);
        for file in &tool.files {
            if wanted {
                sizes.insert(&file.path, file.bytes);
            }
            match file.state(root, Check::Hash)? {
                FileState::Intact => continue,
                FileState::Missing => missing = true,
                FileState::Damaged => damaged = true,
            }
            if wanted {
                downloads.insert(&file.path, file);
            }
        }
        let state = if damaged {
            "DAMAGED"
        } else if missing {
            "NOT INSTALLED"
        } else if !tool.is_unpacked(root) {
            "NOT UNPACKED"
        } else if !tool.is_built(root) {
            "NOT BUILT"
        } else {
            "installed"
        };
        say(format!(
            "\n{} ({})\n  license:    {}\n  download:   {}\n  disk space: {}\n  state:      {state}{}",
            tool.name,
            tool.version,
            tool.license,
            size(tool.download_bytes()),
            size(tool.disk_bytes()),
            match work(tool) {
                Some(work) if !wanted => format!(", only for `doctor --with {work}`"),
                _ => String::new(),
            },
        ))?;
    }
    let downloaded: u64 = sizes.values().sum();
    let wanted: Vec<_> = catalog.tools.iter().filter(is_wanted).collect();
    let unpacked: u64 = wanted.iter().map(|tool| tool.unpacked_bytes).sum();
    say(format!(
        "\nTogether: {} of downloads, {} of disk space",
        size(downloaded),
        size(downloaded + unpacked),
    ))?;

    if !downloads.is_empty() {
        say("\nTo download:".to_string())?;
        for file in downloads.values() {
            say(format!("  {} from {}", size(file.bytes), file.url))?;
        }
        say(format!(
            "Type `yes` to accept the licenses above and download {}:",
            size(downloads.values().map(|file| file.bytes).sum()),
        ))?;
        let mut answer = String::new();
        input
            .read_line(&mut answer)
            .map_err(|err| format!("cannot read the answer: {err}"))?;
        if answer.trim() != "yes" {
            return Err("nothing was downloaded, because the answer was not `yes`".to_string());
        }
        for file in downloads.into_values() {
            say(format!("Downloading {}", file.path))?;
            download(file, root)?;
        }
    }
    for tool in wanted {
        if !tool.is_unpacked(root) {
            say(format!("Unpacking {}", tool.name))?;
            tool.unpack(root)?;
        }
        if !tool.is_built(root) {
            say(format!("Building {}", tool.name))?;
            tool.build(root)?;
        }
    }
    say("\nEverything is installed.".to_string())
}

/// Downloads `file` beside its place and moves it there only when its hash
/// is the recorded one.
fn download(file: &RemoteFile, root: &Path) -> Result<(), String> {
    let path = root.join(&file.path);
    let partial = root.join(format!("{}.part", file.path));
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)
            .map_err(|err| format!("cannot create {}: {err}", folder.display()))?;
    }
    let status = Command::new("curl")
        .args(["--fail", "--location", "--retry", "5", "--progress-bar"])
        .arg("--output")
        .arg(&partial)
        .arg(&file.url)
        .status()
        .map_err(|err| format!("cannot run curl: {err}"))?;
    if !status.success() {
        let _ = std::fs::remove_file(&partial);
        return Err(format!("cannot download {}: curl {status}", file.url));
    }
    let found = hash::of_file(&partial)?;
    if found != file.sha256 {
        let _ = std::fs::remove_file(&partial);
        return Err(format!(
            "refused {}: its SHA-256 is {found}, not the recorded {}",
            file.url, file.sha256
        ));
    }
    std::fs::rename(&partial, &path)
        .map_err(|err| format!("cannot write {}: {err}", path.display()))
}

fn size(bytes: u64) -> String {
    format!("{:.2} GB", bytes as f64 / 1e9)
}
