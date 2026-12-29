//! The tools and models `calyx_gen` uses, each pinned to exact files, and
//! whether they are installed in the Calyx Tools folder.

use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use zip::ZipArchive;

use crate::hash;
use crate::tarball;

/// NVIDIA's libraries for stable-diffusion.cpp, which only the Windows build needs.
pub const CUDA_RUNTIME: &str = "CUDA runtime for stable-diffusion.cpp";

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
    /// The folder its files, which are then zips or `.tar.gz` files, are unpacked
    /// to in order. A file in a later one replaces one with the same name.
    pub unpack: Option<String>,
    #[serde(default)]
    pub unpacked_bytes: u64,
    /// How to make a program from its files, for a tool that comes as source
    /// code.
    pub build: Option<Build>,
    /// The work that alone needs it, such as `video`. `doctor` installs it only for
    /// `--with` this word.
    pub only_for: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    /// A batch file for Windows, or a shell script elsewhere, which runs in the
    /// folder of the unpacked files.
    pub script: String,
    /// The file it makes there last.
    pub makes: String,
    /// Files that the script reads, by their names in that folder.
    #[serde(default)]
    pub files: BTreeMap<String, String>,
}

impl Build {
    /// The script and the files it reads, by their names.
    fn sources(&self) -> impl Iterator<Item = (&str, &str)> {
        let files = self.files.iter();
        let files = files.map(|(name, text)| (name.as_str(), text.as_str()));
        files.chain([(BUILT_WITH, self.script.as_str())])
    }
}

/// The script in the folder of a tool that was built with it.
const BUILT_WITH: &str = if cfg!(windows) {
    "build.bat"
} else {
    "build.sh"
};

/// A file to download, and where it goes in the Calyx Tools folder.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteFile {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
    pub url: String,
    /// The files to unpack from this archive, instead of all. A name that ends with
    /// `/` is a folder.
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
    /// The catalog this version of `calyx_gen` is tested with. The programs in it
    /// are for this operating system, and the models are the same on all.
    pub fn built_in() -> Self {
        let parse = |text| Self::parse(text).expect("the built-in catalog is valid");
        let catalog = parse(include_str!("catalog.toml"));
        if cfg!(windows) {
            return catalog;
        }
        catalog.with_programs(parse(include_str!("catalog-linux.toml")))
    }

    /// This catalog with each tool of `programs` in place of the one with its name,
    /// and without what only the Windows programs need. GEM-X is installed by a script
    /// for Windows alone, so there is no work with videos elsewhere.
    fn with_programs(mut self, programs: Self) -> Self {
        self.tools
            .retain(|tool| tool.name != CUDA_RUNTIME && tool.only_for.as_deref() != Some("video"));
        for program in programs.tools {
            let own = self.tools.iter_mut().find(|tool| tool.name == program.name);
            *own.expect("the catalog has every program") = program;
        }
        self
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
        if intact && tool.is_unpacked(root) && tool.is_built(root) {
            Ok(tool)
        } else {
            let with = match &tool.only_for {
                Some(work) => format!(" --with {work}"),
                None => String::new(),
            };
            Err(format!(
                "{name} is not installed in {}; run `calyx_gen doctor{with}`",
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

    /// The hashes of what decides its results: its downloads, and the files its script
    /// reads, such as a list of packages.
    pub fn hashes(&self) -> Vec<String> {
        let listed = self.build.iter().flat_map(|build| build.files.values());
        // Git may check the catalog out with either kind of line end.
        let listed = listed.map(|text| hash::of_bytes(text.replace("\r\n", "\n").as_bytes()));
        let files = self.files.iter().map(|file| file.sha256.clone());
        files.chain(listed).collect()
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

    /// Whether its program was made by the script it has now. True for a tool that
    /// is not built.
    pub fn is_built(&self, root: &Path) -> bool {
        let Some(build) = &self.build else {
            return true;
        };
        let folder = self.folder(root);
        // Git may check the catalog out with either kind of line end.
        let same = build.sources().all(|(name, text)| {
            std::fs::read_to_string(folder.join(name))
                .is_ok_and(|found| found.lines().eq(text.lines()))
        });
        same && folder.join(&build.makes).is_file()
    }

    /// Makes its program.
    pub fn build(&self, root: &Path) -> Result<(), String> {
        let Some(build) = &self.build else {
            return Ok(());
        };
        let folder = self.folder(root);
        let failed = |err: String| format!("cannot build {}: {err}", self.name);
        // A script that fails must not leave the program of an older one.
        let program = folder.join(&build.makes);
        if program.exists() {
            std::fs::remove_file(&program).map_err(|err| failed(err.to_string()))?;
        }
        for (name, text) in build.sources() {
            std::fs::write(folder.join(name), text).map_err(|err| failed(err.to_string()))?;
        }
        let mut command = if cfg!(windows) {
            Command::new(folder.join(BUILT_WITH))
        } else {
            let mut shell = Command::new("sh");
            shell.arg(BUILT_WITH);
            shell
        };
        let output = command
            .current_dir(&folder)
            .output()
            .map_err(|err| failed(err.to_string()))?;
        if output.status.success() && program.is_file() {
            return Ok(());
        }
        let said =
            String::from_utf8_lossy(&output.stdout) + String::from_utf8_lossy(&output.stderr);
        let lines: Vec<_> = said.lines().collect();
        let last = lines[lines.len().saturating_sub(15)..].join("\n");
        Err(failed(last))
    }

    fn folder(&self, root: &Path) -> PathBuf {
        root.join(self.unpack.as_deref().unwrap_or_default())
    }

    /// The files it unpacks and their sizes.
    fn unpacked_files(&self, root: &Path) -> Result<BTreeMap<PathBuf, u64>, String> {
        let mut files = BTreeMap::new();
        for file in &self.files {
            let path = root.join(&file.path);
            if tarball::is_one(&path) {
                files.extend(tarball::files(&path, &|name| file.unpacks(name))?);
                continue;
            }
            let mut zip = open_zip(&path)?;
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

    /// Unpacks its archives into its folder.
    pub fn unpack(&self, root: &Path) -> Result<(), String> {
        let Some(folder) = &self.unpack else {
            return Ok(());
        };
        let folder = root.join(folder);
        for file in &self.files {
            let path = root.join(&file.path);
            let unpacked = if tarball::is_one(&path) {
                tarball::unpack(&path, &folder, &|name| file.unpacks(name))
            } else {
                let mut zip = open_zip(&path)?;
                if file.unpack_only.is_empty() {
                    zip.extract(&folder).map_err(|err| err.to_string())
                } else {
                    let mut names = file.unpack_only.iter();
                    names.try_for_each(|name| unpack_some(&mut zip, name, &folder))
                }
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
        self.unpack_only.is_empty() || self.unpack_only.iter().any(|only| is_in(only, name))
    }
}

/// Whether `name` is the file `only`, or in it when that is a folder.
fn is_in(only: &str, name: &str) -> bool {
    only == name || (only.ends_with('/') && name.starts_with(only))
}

/// Unpacks the file or folder `only`.
fn unpack_some(zip: &mut ZipArchive<File>, only: &str, folder: &Path) -> Result<(), String> {
    let mut found = false;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|err| err.to_string())?;
        if entry.is_dir() || !is_in(only, entry.name()) {
            continue;
        }
        found = true;
        let name = entry
            .enclosed_name()
            .ok_or_else(|| format!("{} is outside", entry.name()))?;
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().unwrap_or(folder))
            .and_then(|()| File::create(&path))
            .and_then(|mut file| std::io::copy(&mut entry, &mut file))
            .map_err(|err| err.to_string())?;
    }
    if found {
        Ok(())
    } else {
        Err(format!("it has no {only}"))
    }
}

fn open_zip(path: &Path) -> Result<ZipArchive<File>, String> {
    let file = File::open(path).map_err(|err| format!("cannot open {}: {err}", path.display()))?;
    ZipArchive::new(file).map_err(|err| format!("cannot read {}: {err}", path.display()))
}
