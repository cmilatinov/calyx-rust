//! The folders the content browser has listed.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use calyx_engine::assets::AssetRegistry;
use calyx_engine::profile_scope;
use uuid::Uuid;

/// One entry of a listed folder.
#[derive(Clone)]
pub(crate) struct ListedEntry {
    pub(super) path: PathBuf,
    pub(super) is_dir: bool,
    /// The asset the file is, when it is one.
    pub(super) asset_id: Option<Uuid>,
    /// Its name in lower case, which the search looks in and the order comes from.
    folded: String,
}

impl ListedEntry {
    pub(super) fn name(&self) -> &str {
        file_name_str(&self.path).unwrap_or_default()
    }
}

/// The folders the content browser has listed, kept until the watcher
/// reports a file created, removed or renamed, or the registry registers or
/// forgets an asset file, so drawing the panel reads no directory and
/// resolves no path when nothing changed. Loading and evicting assets, as
/// thumbnail jobs do, keeps them.
#[derive(Default)]
pub(crate) struct FolderListings {
    /// The registry's file change count and metadata epoch the listings
    /// reflect.
    stamp: Option<(u64, u64)>,
    /// Each listed folder's subfolders, by name.
    /// Shared, so drawing a folder copies no list.
    subfolders: HashMap<PathBuf, Rc<[PathBuf]>>,
    /// Each listed folder's entries other than `.meta` files: the folders by name,
    /// then the files by name.
    entries: HashMap<PathBuf, Rc<[ListedEntry]>>,
    /// The last search and what it found.
    found: Option<(PathBuf, String, Rc<[ListedEntry]>)>,
}

impl FolderListings {
    /// Forgets every listing when the registry reports a change since they
    /// were made.
    pub(crate) fn refresh(&mut self, registry: &AssetRegistry) {
        let stamp = (registry.file_change_count(), registry.meta_epoch());
        if self.stamp != Some(stamp) {
            self.subfolders.clear();
            self.entries.clear();
            self.found = None;
            self.stamp = Some(stamp);
        }
    }

    pub(super) fn subfolders(&mut self, folder: &Path) -> Rc<[PathBuf]> {
        if let Some(subfolders) = self.subfolders.get(folder) {
            return subfolders.clone();
        }
        self.subfolders
            .entry(folder.to_path_buf())
            .or_insert_with(|| {
                profile_scope!("List subfolders");
                let mut folders: Vec<_> = fs::read_dir(folder)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter(|entry| entry.file_type().is_ok_and(|ty| ty.is_dir()))
                    .map(|entry| entry.path())
                    .filter(|path| {
                        let has_name = file_name_str(path).is_some();
                        if !has_name {
                            warn_skipped_entry(path);
                        }
                        has_name
                    })
                    .collect();
                folders.sort_by_cached_key(|path| {
                    file_name_str(path).unwrap_or_default().to_lowercase()
                });
                folders.into()
            })
            .clone()
    }

    /// The files under `folder` whose names contain `query`, in upper or lower case, by
    /// folder.
    pub(super) fn search(
        &mut self,
        folder: &Path,
        query: &str,
        registry: &AssetRegistry,
    ) -> Rc<[ListedEntry]> {
        let query = query.to_lowercase();
        if let Some((searched, last, found)) = &self.found {
            if searched == folder && *last == query {
                return found.clone();
            }
        }
        profile_scope!("Search assets");
        let mut found = Vec::new();
        self.add_found(folder, &query, registry, &mut found);
        let found: Rc<[_]> = found.into();
        self.found = Some((folder.to_path_buf(), query, found.clone()));
        found
    }

    fn add_found(
        &mut self,
        folder: &Path,
        query: &str,
        registry: &AssetRegistry,
        found: &mut Vec<ListedEntry>,
    ) {
        for entry in self.entries(folder, registry).iter() {
            if entry.is_dir {
                self.add_found(&entry.path, query, registry, found);
            } else if entry.folded.contains(query) {
                found.push(entry.clone());
            }
        }
    }

    /// Whether the entries of `folder` are listed, so drawing it reads no
    /// directory.
    #[cfg(test)]
    pub(crate) fn is_listed(&self, folder: &Path) -> bool {
        self.entries.contains_key(folder)
    }

    pub(crate) fn entries(&mut self, folder: &Path, registry: &AssetRegistry) -> Rc<[ListedEntry]> {
        if let Some(entries) = self.entries.get(folder) {
            return entries.clone();
        }
        self.entries
            .entry(folder.to_path_buf())
            .or_insert_with(|| {
                profile_scope!("List folder");
                let Ok(entries) = fs::read_dir(folder) else {
                    return Rc::from([]);
                };
                let mut entries: Vec<_> = entries
                    .flatten()
                    .filter_map(|entry| {
                        let path = entry.path();
                        // The listing holds the type, so only a link is looked up.
                        let is_dir = match entry.file_type() {
                            Ok(ty) if !ty.is_symlink() => ty.is_dir(),
                            _ => path.is_dir(),
                        };
                        if !is_dir && path.extension().and_then(|e| e.to_str()) == Some("meta") {
                            return None;
                        }
                        let Some(name) = file_name_str(&path) else {
                            warn_skipped_entry(&path);
                            return None;
                        };
                        let folded = name.to_lowercase();
                        let asset_id = (!is_dir)
                            .then(|| registry.asset_id_from_path(&path))
                            .flatten();
                        Some(ListedEntry {
                            path,
                            is_dir,
                            asset_id,
                            folded,
                        })
                    })
                    .collect();
                entries.sort_by(|a, b| (!a.is_dir, &a.folded).cmp(&(!b.is_dir, &b.folded)));
                entries.into()
            })
            .clone()
    }
}

/// Returns the last component of `path` as text, or `None` when the path has
/// no file name or the name is not valid UTF-8.
pub(super) fn file_name_str(path: &Path) -> Option<&str> {
    path.file_name()?.to_str()
}

/// Warns once per path that an entry was skipped because its name is not valid
/// UTF-8. A folder is listed many times, so the warning is deduplicated.
fn warn_skipped_entry(path: &Path) {
    calyx_engine::logging::warn_once(format!("content_browser:skipped:{path:?}"), || {
        format!(
            "Skipping entry whose file name is not valid UTF-8: path={}",
            path.display()
        )
    });
}
