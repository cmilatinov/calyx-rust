//! The tools and models `calyx_gen` uses, each pinned to exact files, and
//! whether they are installed in the Calyx Tools folder.

use std::fs::File;
use std::path::Path;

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
    /// The folder its files, which are then zips, are unpacked to.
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

    /// Whether every file in its zips is in its folder with its full size.
    /// True for a tool that is not unpacked.
    pub fn is_unpacked(&self, root: &Path) -> bool {
        let Some(folder) = &self.unpack else {
            return true;
        };
        let folder = root.join(folder);
        self.files.iter().all(|file| {
            let Ok(mut zip) = open_zip(&root.join(&file.path)) else {
                return false;
            };
            (0..zip.len()).all(|index| {
                zip.by_index_raw(index).is_ok_and(|entry| {
                    entry.is_dir()
                        || entry.enclosed_name().is_some_and(|name| {
                            std::fs::metadata(folder.join(name))
                                .is_ok_and(|found| found.len() == entry.size())
                        })
                })
            })
        })
    }

    /// Unpacks its zips into its folder.
    pub fn unpack(&self, root: &Path) -> Result<(), String> {
        let Some(folder) = &self.unpack else {
            return Ok(());
        };
        let folder = root.join(folder);
        for file in &self.files {
            open_zip(&root.join(&file.path))?
                .extract(&folder)
                .map_err(|err| {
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
}

fn open_zip(path: &Path) -> Result<ZipArchive<File>, String> {
    let file = File::open(path).map_err(|err| format!("cannot open {}: {err}", path.display()))?;
    ZipArchive::new(file).map_err(|err| format!("cannot read {}: {err}", path.display()))
}
