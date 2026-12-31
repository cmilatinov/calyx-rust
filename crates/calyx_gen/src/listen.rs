//! The listening page: every sound of a project with its name, for a person to
//! judge. An agent cannot hear.

use std::path::{Path, PathBuf};

use base64::prelude::{Engine, BASE64_STANDARD};
use serde::Deserialize;

use crate::audio::{Clip, RATE};
use crate::recording::{Measured, Take};

/// How much the page plays before and after the seam of a loop.
const AROUND_SEAM: usize = 3 * RATE;

/// What the page reads of a `record.json`. That of an asset which is no sound
/// has other fields.
#[derive(Deserialize)]
struct Record {
    asset: String,
    description: String,
    request: Request,
    sounds: Vec<Measured>,
    #[serde(default)]
    takes: Vec<Take>,
}

#[derive(Deserialize)]
struct Request {
    seed: u64,
}

/// Writes `listen.html` to `folder`, with every sound whose record is in it,
/// and returns its path.
pub fn write_page(folder: &Path) -> Result<PathBuf, String> {
    let mut records = Vec::new();
    find_records(folder, &mut records)
        .map_err(|err| format!("cannot read {}: {err}", folder.display()))?;
    records.sort_by(|a, b| a.asset.cmp(&b.asset));
    let mut page = String::from(HEAD);
    for record in &records {
        page += &format!(
            "<h2>{}</h2>\n<p>{} (seed {})</p>\n",
            escape(&record.asset),
            escape(&record.description),
            record.request.seed,
        );
        page += &rows(folder, &record.asset, &record.sounds)?;
        for take in &record.takes {
            let chosen = if take.chosen {
                ", the one in the game"
            } else {
                ""
            };
            page += &format!("<h3>Take {} (seed {}){chosen}</h3>\n", take.take, take.seed);
            if let Some(problem) = &take.problem {
                page += &format!("<p>{}</p>\n", escape(problem));
            }
            page += &rows(folder, &record.asset, &take.sounds)?;
        }
    }
    let path = folder.join("listen.html");
    std::fs::write(&path, page).map_err(|err| format!("cannot write {}: {err}", path.display()))?;
    Ok(path)
}

fn find_records(folder: &Path, records: &mut Vec<Record>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            find_records(&path, records)?;
        } else if path.ends_with("record.json") {
            records.extend(serde_json::from_slice::<Record>(&std::fs::read(&path)?).ok());
        }
    }
    Ok(())
}

fn rows(folder: &Path, asset: &str, sounds: &[Measured]) -> Result<String, String> {
    sounds
        .iter()
        // Somebody may have deleted the sound and not its record.
        .filter(|sound| folder.join(asset).join(&sound.file).is_file())
        .map(|sound| row(folder, asset, sound))
        .collect()
}

fn row(folder: &Path, asset: &str, sound: &Measured) -> Result<String, String> {
    let file = format!("{asset}/{}", sound.file);
    let address: Vec<_> = file.split('/').map(urlencoding::encode).collect();
    let looped = if sound.seam.is_some() { " loop" } else { "" };
    let mut row = format!(
        "<div><b>{}</b><audio controls{looped} src=\"{}\"></audio>\
         <span>{:.2} s, {:.1} LUFS, peak {:.1} dB</span></div>\n",
        escape(&file),
        address.join("/"),
        sound.length_seconds,
        sound.loudness_lufs,
        sound.peak_db,
    );
    if let Some(seam) = &sound.seam {
        // A browser may pause for a moment where a loop starts again, so this
        // is one file that runs across the seam.
        let clip = Clip::read(&folder.join(&file))?.around_seam(AROUND_SEAM);
        row += &format!(
            "<div><b>Its seam, after {:.1} s</b>\
             <audio controls src=\"data:audio/wav;base64,{}\"></audio>\
             <span>{:+.1} dB louder after it; up to {:.1} dB elsewhere</span></div>\n",
            clip.seconds() / 2.0,
            BASE64_STANDARD.encode(clip.to_wav()),
            seam.level_change_db,
            seam.largest_level_change_db,
        );
    }
    Ok(row)
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

const HEAD: &str = r#"<!DOCTYPE html>
<html lang="en">
<meta charset="utf-8">
<title>Generated sounds</title>
<style>
  body { font: 16px system-ui, sans-serif; max-width: 60rem; margin: 2rem auto; padding: 0 1rem; }
  h2 { margin: 2rem 0 0; }
  h3 { margin: 1rem 0 0; font-size: 16px; }
  div { display: flex; flex-wrap: wrap; align-items: center; gap: 1rem; margin: .5rem 0; }
  b { width: 20rem; overflow-wrap: anywhere; }
  span { color: #666; font-size: 14px; }
</style>
<h1>Generated sounds</h1>
"#;
