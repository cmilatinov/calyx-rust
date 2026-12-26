//! The `.cxassets` file: one read-only file holding the assets of a game and
//! the engine. `docs/design/assets/asset-files.md` describes the format.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Cursor, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use path_absolutize::Absolutize;
use relative_path::RelativePath;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zstd::bulk::Compressor;
use zstd::zstd_safe::CParameter;

use crate::assets::{AssetMetaData, AssetSource, FolderSource};
use crate::error::BoxedError;

/// The first bytes of a `.cxassets` file.
const MAGIC: [u8; 8] = *b"CXASSETS";
/// The format this build writes, and the only one it opens.
const FORMAT: u32 = 4;
/// The magic, the format number and the index's packed size.
const HEADER_SIZE: u64 = 8 + 4 + 8;
/// The largest unpacked index a file may hold, so a damaged one cannot fill
/// the memory. It has room for some hundred thousand files.
const MAX_INDEX_SIZE: u64 = 64 << 20;

/// Which asset folder a file in a `.cxassets` file came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArchiveRoot {
    /// The project's asset folder.
    Project,
    /// The engine's asset folder.
    Engine,
}

/// An asset the packager left out, by its id and name, so loading it can say
/// what is missing.
pub(super) type LeftOutAsset = (Uuid, String);

#[derive(Serialize, Deserialize)]
struct Index {
    files: Vec<IndexEntry>,
    left_out: Vec<LeftOutAsset>,
}

/// One file in the index. The files' contents follow the index in its order,
/// each a zstd frame of its own with a checksum.
#[derive(Serialize, Deserialize)]
struct IndexEntry {
    root: ArchiveRoot,
    /// The file's path below its root, with `/` between its parts.
    path: String,
    /// The ids, names and types of the asset and its sub-assets, or `None`
    /// for a file that is no asset but is used by one.
    meta: Option<AssetMetaData>,
    packed_size: u64,
    size: u64,
}

/// Collects files and writes them into one `.cxassets` file.
pub(super) struct ArchiveWriter {
    compressor: Compressor<'static>,
    index: Vec<IndexEntry>,
    contents: Vec<u8>,
}

impl ArchiveWriter {
    pub(super) fn new() -> io::Result<Self> {
        let mut compressor = Compressor::new(zstd::DEFAULT_COMPRESSION_LEVEL)?;
        compressor.set_parameter(CParameter::ChecksumFlag(true))?;
        Ok(Self {
            compressor,
            index: Vec::new(),
            contents: Vec::new(),
        })
    }

    /// Adds the file `path` below `root`. `forms` holds each content its reader
    /// can take for it, and the one that packs smallest is stored.
    pub(super) fn add(
        &mut self,
        root: ArchiveRoot,
        path: String,
        meta: Option<AssetMetaData>,
        forms: &[Vec<u8>],
    ) -> io::Result<()> {
        let mut smallest: Option<(Vec<u8>, usize)> = None;
        for form in forms {
            let packed = self.compressor.compress(form)?;
            if smallest
                .as_ref()
                .is_none_or(|(best, _)| packed.len() < best.len())
            {
                smallest = Some((packed, form.len()));
            }
        }
        let (packed, size) = smallest.ok_or(io::ErrorKind::InvalidInput)?;
        self.index.push(IndexEntry {
            root,
            path,
            meta,
            packed_size: packed.len() as u64,
            size: size as u64,
        });
        self.contents.extend(packed);
        Ok(())
    }

    /// Writes the added files to a `.cxassets` file at `path`, replacing any
    /// file there, with the names of the assets that are `left_out` of it.
    pub(super) fn finish(
        mut self,
        path: &Path,
        left_out: Vec<LeftOutAsset>,
    ) -> Result<(), BoxedError> {
        let count = self.index.len();
        let index = serde_json::to_vec(&Index {
            files: self.index,
            left_out,
        })?;
        if index.len() as u64 > MAX_INDEX_SIZE {
            return Err(format!("{} has too many assets for one file", path.display()).into());
        }
        let index = self.compressor.compress(&index)?;
        let write = || {
            let mut file = File::create(path)?;
            file.write_all(&MAGIC)?;
            file.write_all(&FORMAT.to_le_bytes())?;
            file.write_all(&(index.len() as u64).to_le_bytes())?;
            file.write_all(&index)?;
            file.write_all(&self.contents)
        };
        write().map_err(|err| format!("Failed to write {}: {err}", path.display()))?;
        log::info!("Packed {} files into {}", count, path.display());
        Ok(())
    }
}

/// A file in an open `.cxassets` file.
struct ArchiveFile {
    /// Its path as the registry names it; see [`ArchiveSource::root`].
    path: PathBuf,
    meta: Option<AssetMetaData>,
    offset: u64,
    packed_size: u64,
    size: u64,
}

/// The files of a `.cxassets` file, read-only. Opening it reads only its
/// index, and each file is unpacked by itself when it is read.
///
/// As on disk, the case of a path matters except on Windows.
pub struct ArchiveSource {
    path: PathBuf,
    /// In the index's order.
    files: Vec<ArchiveFile>,
    /// Each file's place in `files`, by the [`lookup_key`] of its path.
    places: HashMap<PathBuf, usize>,
    left_out: Vec<LeftOutAsset>,
}

impl ArchiveSource {
    /// Opens the `.cxassets` file at `path`. A file that is not one, was
    /// written in another format or is damaged gives an error that names it.
    pub fn open(path: &Path) -> Result<Self, BoxedError> {
        let describe = |err| format!("Failed to open the asset file {}: {err}", path.display());
        let absolute = dunce::canonicalize(path).map_err(|err| describe(err.into()))?;
        Self::read_index(absolute).map_err(|err| describe(err).into())
    }

    fn read_index(path: PathBuf) -> Result<Self, BoxedError> {
        let mut file = File::open(&path)?;
        let file_size = file.metadata()?.len();
        let mut magic = [0; MAGIC.len()];
        if file_size < HEADER_SIZE {
            return Err("it is too short to be a .cxassets file".into());
        }
        file.read_exact(&mut magic)?;
        if magic != MAGIC {
            return Err("it is not a .cxassets file".into());
        }
        let mut format = [0; 4];
        file.read_exact(&mut format)?;
        let format = u32::from_le_bytes(format);
        if format != FORMAT {
            return Err(format!(
                "it has format {format}, and this build opens only format {FORMAT}; \
                 package the game again"
            )
            .into());
        }
        let mut index_size = [0; 8];
        file.read_exact(&mut index_size)?;
        let index_size = u64::from_le_bytes(index_size);

        let index = unpack(file.take(index_size), MAX_INDEX_SIZE)
            .map_err(|err| format!("its index is damaged: {err}"))?;
        let Index {
            files: index,
            left_out,
        } = serde_json::from_slice(&index).map_err(|err| format!("its index is damaged: {err}"))?;

        let count = index.len();
        let mut end = HEADER_SIZE.checked_add(index_size);
        let mut files = Vec::with_capacity(count);
        let mut places = HashMap::with_capacity(count);
        for (place, entry) in index.into_iter().enumerate() {
            let offset = end.ok_or("its index is damaged: its sizes are too large")?;
            end = offset.checked_add(entry.packed_size);
            let root = archive_root(&path, entry.root);
            let file_path = RelativePath::new(&entry.path).to_path(&root);
            let inside = file_path.starts_with(&root)
                && file_path != root
                && file_path.absolutize()? == file_path;
            if !inside || places.insert(lookup_key(&file_path)?, place).is_some() {
                return Err(format!("its index is damaged at the file {:?}", entry.path).into());
            }
            files.push(ArchiveFile {
                path: file_path,
                meta: entry.meta,
                offset,
                packed_size: entry.packed_size,
                size: entry.size,
            });
        }
        if end != Some(file_size) {
            return Err(format!("it is cut short or damaged: it has {file_size} bytes").into());
        }
        Ok(Self {
            path,
            files,
            places,
            left_out,
        })
    }

    /// The asset root the files of `root` are below: a folder that would lie
    /// in the `.cxassets` file, so an error naming an asset names the file.
    pub fn root(&self, root: ArchiveRoot) -> PathBuf {
        archive_root(&self.path, root)
    }

    fn file(&self, path: &Path) -> Option<&ArchiveFile> {
        let place = self.places.get(&lookup_key(path).ok()?)?;
        Some(&self.files[*place])
    }
}

impl AssetSource for ArchiveSource {
    fn paths(&self, root: &Path) -> Result<Vec<PathBuf>, BoxedError> {
        let paths = self.files.iter().map(|file| &file.path);
        Ok(paths
            .filter(|path| path.starts_with(root))
            .cloned()
            .collect())
    }

    fn meta(&self, file: &Path) -> Result<Option<AssetMetaData>, BoxedError> {
        Ok(self.file(file).and_then(|file| file.meta.clone()))
    }

    fn resolve(&self, path: &Path) -> Option<PathBuf> {
        self.file(path).map(|file| file.path.clone())
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn Read>> {
        Ok(Box::new(Cursor::new(self.read(path)?)))
    }

    fn is_read_only(&self, _path: &Path) -> bool {
        true
    }

    fn left_out(&self) -> &[LeftOutAsset] {
        &self.left_out
    }

    /// The whole content, checked against its size and checksum. Each read
    /// opens the `.cxassets` file itself, so threads read side by side.
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        let file = self.file(path).ok_or(io::ErrorKind::NotFound)?;
        let read = || {
            let mut archive = File::open(&self.path)?;
            archive.seek(SeekFrom::Start(file.offset))?;
            let bytes = unpack(archive.take(file.packed_size), file.size)?;
            if bytes.len() as u64 != file.size {
                return Err(io::Error::other("its content is cut short"));
            }
            Ok(bytes)
        };
        read().map_err(|err| {
            let (path, archive) = (file.path.display(), self.path.display());
            io::Error::new(
                err.kind(),
                format!("{path} in the asset file {archive} is damaged or unreadable: {err}"),
            )
        })
    }
}

/// An [`ArchiveSource`] beside folders on disk: a path below the `.cxassets`
/// file is read from it, and any other from disk.
pub(super) struct ArchiveWithFolders(pub(super) ArchiveSource);

impl ArchiveWithFolders {
    fn source_of(&self, path: &Path) -> &dyn AssetSource {
        if path.starts_with(&self.0.path) {
            &self.0
        } else {
            &FolderSource
        }
    }
}

impl AssetSource for ArchiveWithFolders {
    fn paths(&self, root: &Path) -> Result<Vec<PathBuf>, BoxedError> {
        self.source_of(root).paths(root)
    }

    fn meta(&self, file: &Path) -> Result<Option<AssetMetaData>, BoxedError> {
        self.source_of(file).meta(file)
    }

    fn resolve(&self, path: &Path) -> Option<PathBuf> {
        self.source_of(path).resolve(path)
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn Read>> {
        self.source_of(path).open(path)
    }

    fn is_read_only(&self, path: &Path) -> bool {
        self.source_of(path).is_read_only(path)
    }

    fn left_out(&self) -> &[LeftOutAsset] {
        self.0.left_out()
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.source_of(path).read(path)
    }
}

fn archive_root(archive: &Path, root: ArchiveRoot) -> PathBuf {
    archive.join(match root {
        ArchiveRoot::Project => "project",
        ArchiveRoot::Engine => "engine",
    })
}

/// What `path` is looked up by: its spelling without `..`, and on Windows
/// without case, as its file systems find files.
fn lookup_key(path: &Path) -> io::Result<PathBuf> {
    let path = path.absolutize()?;
    Ok(if cfg!(windows) {
        path.to_string_lossy().to_lowercase().into()
    } else {
        path.into_owned()
    })
}

/// Unpacks what `packed` holds, checking its checksum. More than `max_size`
/// bytes is an error, so memory grows only with content that is there.
fn unpack(packed: impl Read, max_size: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    zstd::Decoder::new(packed)?
        .take(max_size.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max_size {
        return Err(io::Error::other("its content is longer than it should be"));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests;
