//! Writing a folder into a zip beside it.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

use uuid::Uuid;
use zip::write::{SimpleFileOptions, ZipWriter};

/// The player writes its logs to this folder of a package when it runs from
/// there, so they are not part of the game.
const LOGS_FOLDER: &str = "logs";

/// Writes the package at `folder` to `<folder name>.zip` beside it and returns
/// the zip's path. The zip holds the folder itself, without its logs.
///
/// It replaces a previous zip only once the new one is complete: after an
/// error that file is as it was.
pub(super) fn zip_package(folder: &Path) -> Result<PathBuf, String> {
    let name = folder
        .file_name()
        .and_then(OsStr::to_str)
        .ok_or_else(|| format!("'{}' has no name to give a zip.", folder.display()))?;
    let zip = folder.with_file_name(format!("{name}.zip"));
    let partial = folder.with_file_name(format!("{name}.zip.partial-{}", Uuid::new_v4().simple()));
    let written = write_zip(folder, name, &partial).and_then(|()| fs::rename(&partial, &zip));
    if let Err(error) = written {
        // This run created the file. It is missing when that failed.
        let _ = fs::remove_file(&partial);
        return Err(format!("Failed to write '{}': {error}", zip.display()));
    }
    Ok(zip)
}

fn write_zip(folder: &Path, name: &str, zip: &Path) -> io::Result<()> {
    let mut writer = ZipWriter::new(BufWriter::new(File::create_new(zip)?));
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if !entry.file_name().eq_ignore_ascii_case(LOGS_FOLDER) {
            add(&mut writer, &entry, name)?;
        }
    }
    writer.finish()?.flush()
}

/// Adds the file or folder `entry` to the zip's folder `parent`.
fn add(
    writer: &mut ZipWriter<BufWriter<File>>,
    entry: &fs::DirEntry,
    parent: &str,
) -> io::Result<()> {
    let path = entry.path();
    let name = entry.file_name();
    let name = name.to_str().ok_or_else(|| {
        let message = format!("the name of '{}' is not valid Unicode", path.display());
        io::Error::new(io::ErrorKind::InvalidData, message)
    })?;
    let name = format!("{parent}/{name}");
    if path.is_dir() {
        writer.add_directory(name.as_str(), SimpleFileOptions::default())?;
        for entry in fs::read_dir(&path)? {
            add(writer, &entry?, &name)?;
        }
        return Ok(());
    }
    let mut file = File::open(&path)?;
    // A file of 4 GiB or more needs the larger size fields.
    let large = file.metadata()?.len() >= u64::from(u32::MAX);
    writer.start_file(name, SimpleFileOptions::default().large_file(large))?;
    io::copy(&mut file, writer).map(drop)
}

#[cfg(test)]
mod tests;
