//! Reading the `.tar.gz` files that programs for Linux come in.

use std::fs::File;
use std::path::{Component, Path, PathBuf};

use flate2::read::GzDecoder;
use tar::{Archive, Entry};

type Tarball = GzDecoder<File>;

/// Looks at one thing in a tarball, which has this name.
type Visit<'a> = dyn FnMut(&Path, &mut Entry<Tarball>) -> Result<(), String> + 'a;

/// Whether `path` is named like one.
pub fn is_one(path: &Path) -> bool {
    path.to_string_lossy().ends_with(".tar.gz")
}

/// The files in the one at `path` whose names are `wanted`, and their sizes. It
/// leaves out links, which have no size of their own.
pub fn files(path: &Path, wanted: &dyn Fn(&str) -> bool) -> Result<Vec<(PathBuf, u64)>, String> {
    let mut files = Vec::new();
    each(path, wanted, &mut |name, entry| {
        if entry.header().entry_type().is_file() {
            files.push((name.to_path_buf(), entry.size()));
        }
        Ok(())
    })
    .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    Ok(files)
}

/// Unpacks what is `wanted` in the one at `path` to `folder`, and refuses to write
/// outside of it.
pub fn unpack(path: &Path, folder: &Path, wanted: &dyn Fn(&str) -> bool) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|err| err.to_string())?;
    let mut found = false;
    each(path, wanted, &mut |name, entry| {
        found = true;
        match entry.unpack_in(folder) {
            Ok(true) => Ok(()),
            Ok(false) => Err(format!("{} is outside", name.display())),
            Err(err) => Err(err.to_string()),
        }
    })?;
    if found {
        Ok(())
    } else {
        Err("it has none of the files".to_string())
    }
}

/// Calls `visit` with everything but folders in the one at `path` whose name is
/// `wanted`.
fn each(path: &Path, wanted: &dyn Fn(&str) -> bool, visit: &mut Visit) -> Result<(), String> {
    let failed = |err: std::io::Error| err.to_string();
    let file = File::open(path).map_err(failed)?;
    let mut archive = Archive::new(GzDecoder::new(file));
    for entry in archive.entries().map_err(failed)? {
        let mut entry = entry.map_err(failed)?;
        // Some write `./program` for `program`.
        let name = entry.path().map_err(failed)?;
        let name: PathBuf = name
            .components()
            .filter(|part| *part != Component::CurDir)
            .collect();
        if !entry.header().entry_type().is_dir() && wanted(&name.to_string_lossy()) {
            visit(&name, &mut entry)?;
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests;
