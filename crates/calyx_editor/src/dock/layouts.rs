//! The layout in use and those the user saved, kept in the editor's per-user folder.

use std::io::ErrorKind;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Dock, Path, Place};
use crate::panel::PanelId;

const FILE_NAME: &str = "layouts.json";

/// Makes a layout that is part of the editor.
type BuiltIn = (&'static str, fn() -> Dock);

/// The layouts that are always there.
const BUILT_IN: [BuiltIn; 3] = [
    ("Default", Dock::default_layout),
    ("Large scene", Dock::large_scene),
    ("Animation", Dock::animation),
];

/// A layout under the name that the user gave it.
#[derive(Clone, Debug, PartialEq)]
struct SavedLayout {
    name: String,
    dock: Dock,
}

/// The dock in use, and the layouts to choose from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Layouts {
    dock: Dock,
    /// The layout in use, until the user arranges a panel otherwise.
    chosen: Option<String>,
    saved: Vec<SavedLayout>,
}

impl Default for Layouts {
    fn default() -> Self {
        let (name, dock) = BUILT_IN[0];
        Self {
            dock: dock(),
            chosen: Some(name.to_owned()),
            saved: Vec::new(),
        }
    }
}

impl Layouts {
    pub(crate) fn dock(&self) -> &Dock {
        &self.dock
    }

    /// The name of the layout in use. `None` once the user changed it.
    pub(crate) fn chosen(&self) -> Option<&str> {
        self.chosen.as_deref()
    }

    pub(crate) fn built_in(&self) -> impl Iterator<Item = &str> {
        BUILT_IN.into_iter().map(|(name, _)| name)
    }

    /// The names of the layouts the user saved.
    pub(crate) fn saved(&self) -> impl Iterator<Item = &str> {
        self.saved.iter().map(|layout| layout.name.as_str())
    }

    /// Arranges the panels as in the layout `name`.
    pub(crate) fn choose(&mut self, name: &str) {
        let built_in = BUILT_IN.iter().find(|(other, _)| *other == name);
        let saved = self.saved.iter().find(|layout| layout.name == name);
        let dock = built_in
            .map(|(_, dock)| dock())
            .or(saved.map(|layout| layout.dock.clone()));
        if let Some(dock) = dock {
            self.dock = dock;
            self.chosen = Some(name.to_owned());
        }
    }

    /// Saves the dock in use under a new name, which it returns.
    pub(crate) fn save(&mut self) -> String {
        let names = (1..).map(|number| format!("My layout {number}"));
        let mut free = names.filter(|name| !self.has(name));
        let name = free.next().unwrap_or_default();
        self.saved.push(SavedLayout {
            name: name.clone(),
            dock: self.dock.clone(),
        });
        self.chosen = Some(name.clone());
        name
    }

    /// Whether another layout than `name` is called `new`.
    pub(crate) fn is_taken(&self, name: &str, new: &str) -> bool {
        new.trim() != name && self.has(new.trim())
    }

    /// Calls the saved layout `name` `new`, unless that is empty or taken.
    pub(crate) fn rename(&mut self, name: &str, new: &str) {
        if new.trim().is_empty() || self.is_taken(name, new) {
            return;
        }
        let new = new.trim();
        let Some(layout) = self.saved.iter_mut().find(|layout| layout.name == name) else {
            return;
        };
        layout.name = new.to_owned();
        if self.chosen.as_deref() == Some(name) {
            self.chosen = Some(new.to_owned());
        }
    }

    /// Deletes the saved layout `name`. The panels stay where they are.
    pub(crate) fn delete(&mut self, name: &str) {
        self.saved.retain(|layout| layout.name != name);
        if self.chosen.as_deref() == Some(name) && !self.has(name) {
            self.chosen = None;
        }
    }

    fn has(&self, name: &str) -> bool {
        self.built_in().any(|other| other == name) || self.saved().any(|other| other == name)
    }

    /// Brings `panel` to the front, and opens it when it is closed.
    pub(crate) fn show(&mut self, panel: PanelId) {
        if !self.dock.contains(panel) {
            self.chosen = None;
        }
        self.dock.show(panel);
    }

    /// Closes `panel`, unless it is the last one.
    pub(crate) fn close(&mut self, panel: PanelId) {
        let mut dock = self.dock.clone();
        dock.close(panel);
        self.arrange(dock);
    }

    /// Moves `panel` to `place`.
    pub(crate) fn move_panel(&mut self, panel: PanelId, place: &Place) {
        self.arrange(self.dock.with_panel_at(panel, place));
    }

    /// Gives the children of the split at `path` these shares.
    pub(crate) fn resize(&mut self, path: &Path, shares: &[f32]) {
        let mut dock = self.dock.clone();
        dock.set_shares(path, shares);
        self.arrange(dock);
    }

    fn arrange(&mut self, dock: Dock) {
        if dock != self.dock {
            self.dock = dock;
            self.chosen = None;
        }
    }

    fn to_stored(&self) -> Stored {
        let value = |dock: &Dock| serde_json::to_value(dock).unwrap_or_default();
        let saved = self.saved.iter();
        Stored {
            dock: value(&self.dock),
            chosen: self.chosen.clone(),
            saved: saved
                .map(|layout| (layout.name.clone(), value(&layout.dock)))
                .collect(),
        }
    }

    /// What of `text` this editor can read. A layout that it cannot does not take the
    /// others with it.
    fn from_text(text: &str) -> Self {
        let stored: Stored = match serde_json::from_str(text) {
            Ok(stored) => stored,
            Err(error) => {
                log::warn!("Could not read the saved layouts: {error}");
                return Self::default();
            }
        };
        let saved = read_saved(stored.saved);
        let Some(dock) = read_dock("in use", stored.dock) else {
            return Self {
                saved,
                ..Self::default()
            };
        };
        let mut layouts = Self {
            dock,
            chosen: None,
            saved,
        };
        layouts.chosen = stored.chosen.filter(|name| layouts.has(name));
        layouts
    }
}

fn read_dock(name: &str, dock: Value) -> Option<Dock> {
    let dock = serde_json::from_value(dock);
    dock.inspect_err(|error| log::warn!("Could not read the layout {name}: {error}"))
        .ok()
}

fn read_saved(saved: Vec<(String, Value)>) -> Vec<SavedLayout> {
    let read = |(name, dock): (String, Value)| {
        let dock = read_dock(&name, dock)?;
        Some(SavedLayout { name, dock })
    };
    saved.into_iter().filter_map(read).collect()
}

/// The file with the layouts. It is not in the project, so they are the same in every
/// project.
///
/// Several editors can be open on it. The dock in use is that of the editor that wrote
/// last. Of the saved layouts, an editor writes only what it saved, renamed or deleted
/// itself, into the list that the file has by then. Two editors that write in the same
/// instant can still lose a change of one of them, as nothing locks the file.
///
/// eframe's storage would not do: every open editor writes all of it again and again.
pub(crate) struct LayoutFile {
    /// `None` when the system has no folder for it.
    path: Option<PathBuf>,
    /// The layouts as this editor last read or wrote them.
    last: Layouts,
}

impl LayoutFile {
    /// The file in `folder` and the layouts in it, or the default one when it has none.
    pub(crate) fn open(folder: Option<PathBuf>) -> (Self, Layouts) {
        let path = folder.map(|folder| folder.join(FILE_NAME));
        let text = path.as_ref().map(std::fs::read_to_string);
        let layouts = match text {
            Some(Ok(text)) if !text.is_empty() => Layouts::from_text(&text),
            Some(Err(error)) if error.kind() != ErrorKind::NotFound => {
                log::warn!("Could not read the saved layouts: {error}");
                Layouts::default()
            }
            _ => Layouts::default(),
        };
        let last = layouts.clone();
        (Self { path, last }, layouts)
    }

    /// Writes `layouts` if they changed since the last time, and gives them the saved
    /// layouts of other editors. A file that cannot be read stays as it is, and the next
    /// call tries again.
    ///
    /// Returns the old and the new name of each layout that got another one, because
    /// another editor saved one with the same name.
    pub(crate) fn store(&mut self, layouts: &mut Layouts) -> Vec<(String, String)> {
        let Some(path) = self.path.as_ref().filter(|_| *layouts != self.last) else {
            return Vec::new();
        };
        let mut stored = layouts.to_stored();
        let mut renamed = Vec::new();
        match std::fs::read_to_string(path) {
            Ok(text) if !text.is_empty() => match serde_json::from_str::<Stored>(&text) {
                Ok(file) => {
                    renamed = stored.take_changes_into(file.saved, &self.last.to_stored().saved);
                }
                Err(error) => {
                    log::warn!("Not saving the layouts, as {path:?} cannot be read: {error}");
                    return Vec::new();
                }
            },
            Err(error) if error.kind() != ErrorKind::NotFound => {
                log::warn!("Not saving the layouts, as {path:?} cannot be read: {error}");
                return Vec::new();
            }
            _ => {}
        }
        let text = serde_json::to_string(&stored).unwrap_or_default();
        let folder = path.parent().map_or(Ok(()), std::fs::create_dir_all);
        match folder.and_then(|()| std::fs::write(path, &text)) {
            Ok(()) => {
                layouts.saved = read_saved(stored.saved);
                layouts.chosen = stored.chosen;
                self.last = layouts.clone();
                renamed
            }
            Err(error) => {
                log::warn!("Could not save the layouts: {error}");
                Vec::new()
            }
        }
    }
}

/// The layouts as they are stored.
#[derive(Serialize, Deserialize)]
struct Stored {
    dock: Value,
    chosen: Option<String>,
    saved: Vec<(String, Value)>,
}

impl Stored {
    /// Replaces the saved layouts with those of `file`, changed as this editor changed
    /// its own since they were `last`. Returns the old and new names of its own that had
    /// to change.
    fn take_changes_into(
        &mut self,
        file: Vec<(String, Value)>,
        last: &[(String, Value)],
    ) -> Vec<(String, String)> {
        let mut renamed = Vec::new();
        let is_known = |name: &str| last.iter().any(|(other, _)| other == name);
        let (known, new): (Vec<_>, Vec<_>) = file.into_iter().partition(|(name, _)| is_known(name));
        let mut saved = Vec::new();
        for layout in std::mem::take(&mut self.saved) {
            if last.contains(&layout) {
                // Unchanged here, so the file has what became of it.
                saved.extend(known.iter().find(|(name, _)| *name == layout.0).cloned());
            } else {
                saved.push(layout);
            }
        }
        for index in 0..saved.len() {
            // Another editor can have saved one under the same name.
            let name = saved[index].0.clone();
            let is_taken = |name: &str| new.iter().chain(&saved).any(|(other, _)| other == name);
            if new.iter().any(|(other, _)| *other == name) {
                let mut names = (2..).map(|number| format!("{name} {number}"));
                let free = names.find(|name| !is_taken(name)).unwrap_or_default();
                if self.chosen.as_ref() == Some(&name) {
                    self.chosen = Some(free.clone());
                }
                saved[index].0 = free.clone();
                renamed.push((name, free));
            }
        }
        saved.extend(new);
        self.saved = saved;
        let is_built_in = |name: &str| BUILT_IN.iter().any(|(other, _)| *other == name);
        let has =
            |name: &str| is_built_in(name) || self.saved.iter().any(|(other, _)| other == name);
        self.chosen = self.chosen.take().filter(|name| has(name));
        renamed
    }
}

#[cfg(test)]
mod tests;
