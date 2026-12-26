//! The tools and models `calyx_gen` uses, each pinned to exact files, and
//! whether they are installed in the Calyx Tools folder.

use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use zip::ZipArchive;

use crate::hash;

/// The folder of the tools, the models and the stored stages, outside the
/// repository so that all worktrees share it.
pub const DEFAULT_ROOT: &str = r"C:\Program Files\Calyx Tools";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    #[serde(rename = "tool")]
    pub tools: Vec<Tool>,
}

/// One tool or model.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    pub name: String,
    pub version: String,
    pub license: String,
    #[serde(rename = "file")]
    pub files: Vec<RemoteFile>,
    /// The folder its files, which are then zips, are unpacked to in order. A
    /// file in a later zip replaces one with the same name.
    pub unpack: Option<String>,
    #[serde(default)]
    pub unpacked_bytes: u64,
}

/// A file to download, and where it goes in the Calyx Tools folder.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteFile {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
    pub url: String,
    /// The files to unpack from this zip, instead of all.
    #[serde(default)]
    pub unpack_only: Vec<String>,
}

/// How closely to look at the installed files.
#[derive(Clone, Copy, PartialEq)]
pub enum Check {
    /// Compare sizes, which takes no time.
    Size,
    /// Also compare every download with its recorded hash, which reads
    /// all of it.
    Hash,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FileState {
    Intact,
    Missing,
    Damaged,
}

impl Catalog {
    /// The catalog this version of `calyx_gen` is tested with.
    pub fn built_in() -> Self {
        Self::parse(include_str!("catalog.toml")).expect("the built-in catalog is valid")
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|err| err.to_string())
    }

    /// The tool called `name`, once it is installed in `root`.
    pub fn installed(&self, root: &Path, name: &str) -> Result<&Tool, String> {
        let tool = self
            .tools
            .iter()
            .find(|tool| tool.name == name)
            .ok_or_else(|| format!("the catalog has no {name}"))?;
        let intact = tool
            .files
            .iter()
            .all(|file| file.state(root, Check::Size) == Ok(FileState::Intact));
        if intact && tool.is_unpacked(root) {
            Ok(tool)
        } else {
            Err(format!(
                "{name} is not installed in {}; run `calyx_gen doctor`",
                root.display()
            ))
        }
    }
}

impl Tool {
    pub fn download_bytes(&self) -> u64 {
        self.files.iter().map(|file| file.bytes).sum()
    }

    /// What it takes on disk: its downloads, which stay, and their contents.
    pub fn disk_bytes(&self) -> u64 {
        self.download_bytes() + self.unpacked_bytes
    }

    /// Whether every file it unpacks is in its folder with its full size.
    /// True for a tool that is not unpacked.
    pub fn is_unpacked(&self, root: &Path) -> bool {
        let Some(folder) = &self.unpack else {
            return true;
        };
        let folder = root.join(folder);
        self.unpacked_files(root).is_ok_and(|files| {
            files.iter().all(|(name, size)| {
                std::fs::metadata(folder.join(name)).is_ok_and(|found| found.len() == *size)
            })
        })
    }

    /// The files it unpacks and their sizes.
    fn unpacked_files(&self, root: &Path) -> Result<BTreeMap<PathBuf, u64>, String> {
        let mut files = BTreeMap::new();
        for file in &self.files {
            let mut zip = open_zip(&root.join(&file.path))?;
            for index in 0..zip.len() {
                let bad = || format!("cannot read {}", file.path);
                let entry = zip.by_index_raw(index).map_err(|_| bad())?;
                if file.unpacks(entry.name()) && !entry.is_dir() {
                    files.insert(entry.enclosed_name().ok_or_else(bad)?, entry.size());
                }
            }
        }
        Ok(files)
    }

    /// Unpacks its zips into its folder.
    pub fn unpack(&self, root: &Path) -> Result<(), String> {
        let Some(folder) = &self.unpack else {
            return Ok(());
        };
        let folder = root.join(folder);
        for file in &self.files {
            let mut zip = open_zip(&root.join(&file.path))?;
            let unpacked = if file.unpack_only.is_empty() {
                zip.extract(&folder).map_err(|err| err.to_string())
            } else {
                let mut names = file.unpack_only.iter();
                names.try_for_each(|name| unpack_one(&mut zip, name, &folder))
            };
            unpacked.map_err(|err| {
                format!("cannot unpack {} to {}: {err}", file.path, folder.display())
            })?;
        }
        Ok(())
    }
}

impl RemoteFile {
    pub fn state(&self, root: &Path, check: Check) -> Result<FileState, String> {
        let path = root.join(&self.path);
        let Ok(found) = std::fs::metadata(&path) else {
            return Ok(FileState::Missing);
        };
        let intact = found.len() == self.bytes
            && (check == Check::Size || hash::of_file(&path)? == self.sha256);
        Ok(if intact {
            FileState::Intact
        } else {
            FileState::Damaged
        })
    }

    fn unpacks(&self, name: &str) -> bool {
        self.unpack_only.is_empty() || self.unpack_only.iter().any(|only| only == name)
    }
}

fn unpack_one(zip: &mut ZipArchive<File>, name: &str, folder: &Path) -> Result<(), String> {
    let mut entry = zip.by_name(name).map_err(|err| err.to_string())?;
    File::create(folder.join(name))
        .and_then(|mut file| std::io::copy(&mut entry, &mut file))
        .map(|_| ())
        .map_err(|err| err.to_string())
}

fn open_zip(path: &Path) -> Result<ZipArchive<File>, String> {
    let file = File::open(path).map_err(|err| format!("cannot open {}: {err}", path.display()))?;
    ZipArchive::new(file).map_err(|err| format!("cannot read {}: {err}", path.display()))
}
