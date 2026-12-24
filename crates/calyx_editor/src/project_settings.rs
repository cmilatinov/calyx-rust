//! The Project Settings window: the title, executable name, icon, window
//! size, startup scene, maximum sky size, volumes and packaged assets of the
//! project's `project.toml`.

use std::path::{Path, PathBuf};

use calyx_engine::core::Shared;
use calyx_project::Project;
use egui::{Align, ComboBox, DragValue, Grid, Layout, Response, ScrollArea, Slider, TextEdit, Ui};

/// Width of the text fields.
const FIELD_WIDTH: f32 = 280.0;

/// Height the extra assets scroll in.
const EXTRA_ASSETS_HEIGHT: f32 = 90.0;

/// Width of the label column, so that the rows a dialog adds below the
/// fields line up with them.
pub(crate) const LABEL_WIDTH: f32 = 110.0;

/// The open window: a copy of the project holding the edits until they are
/// saved.
pub(crate) struct ProjectSettingsWindow {
    draft: Project,
    /// Why the last save failed.
    error: Option<String>,
}

impl ProjectSettingsWindow {
    /// The window showing what `project`'s file holds now, edits made
    /// outside the editor included.
    pub(crate) fn open(project: &Shared<Project>) -> Result<Self, String> {
        let root = project.read().root_directory().clone();
        let draft = Project::load(root).map_err(|error| error.to_string())?;
        Ok(Self { draft, error: None })
    }

    /// Draws the window and saves into `project` when asked to. Returns
    /// whether the window stays open.
    pub(crate) fn show(&mut self, ctx: &egui::Context, project: &Shared<Project>) -> bool {
        let mut open = true;
        let mut save = false;
        let mut cancel = false;
        egui::Window::new("Project Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                settings_fields(ui, &mut self.draft);
                if let Some(error) = &self.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        cancel = ui.button("Cancel").clicked();
                        save = ui.button("Save").clicked();
                    });
                });
            });
        if save {
            match project.write().save_settings(&self.draft) {
                Ok(()) => return false,
                Err(error) => {
                    log::error!("Failed to save the project settings: {error}");
                    self.error = Some(error.to_string());
                }
            }
        }
        open && !cancel
    }
}

/// The fields that edit `project`'s settings, without saving them. An unset
/// title or executable name shows its default as a hint.
pub(crate) fn settings_fields(ui: &mut Ui, project: &mut Project) {
    let root = project.root_directory().clone();
    let fields = Grid::new("project_settings")
        .num_columns(2)
        .min_col_width(LABEL_WIDTH);
    fields.show(ui, |ui| {
        ui.label("Title");
        let hint = project.name().clone();
        optional_text(ui, "Title", &mut project.window_mut().title, &hint);
        ui.end_row();

        ui.label("Executable name");
        let mut unnamed = project.clone();
        *unnamed.executable_name_mut() = None;
        let hint = unnamed.executable_name();
        optional_text(ui, "Executable name", project.executable_name_mut(), &hint)
            .on_hover_text("Without an extension, which the target platform decides");
        ui.end_row();

        ui.label("Icon");
        optional_path(
            ui,
            "Icon",
            &mut project.window_mut().icon,
            "Calyx icon",
            || pick_file(&root, "Image", &["png", "jpg", "jpeg", "webp"]),
        );
        ui.end_row();

        ui.label("Window size");
        ui.horizontal(|ui| {
            let window = project.window_mut();
            for (size, prefix) in [(&mut window.width, "W "), (&mut window.height, "H ")] {
                // Showing a size of zero, which the player replaces with the
                // default, must not change it.
                ui.add(
                    DragValue::new(size)
                        .prefix(prefix)
                        .range(1..=16384)
                        .clamp_existing_to_range(false),
                );
            }
        });
        ui.end_row();

        ui.label("Startup scene");
        optional_path(
            ui,
            "Startup scene",
            project.startup_scene_mut(),
            "None",
            || pick_file(&root, "Calyx Scene", &["cxscene"]),
        );
        ui.end_row();

        ui.label("Maximum sky size");
        max_sky_width(ui, project.max_sky_width_mut());
        ui.end_row();

        let volume = project.volume_mut();
        for (name, percent) in [
            ("Master volume", &mut volume.master),
            ("Music volume", &mut volume.music),
            ("Effects volume", &mut volume.effects),
            ("UI volume", &mut volume.ui),
        ] {
            ui.label(name);
            ui.add(Slider::new(percent, 0..=100).suffix("%"));
            ui.end_row();
        }

        ui.label("Extra assets");
        extra_assets(ui, project.extra_assets_mut());
        ui.end_row();

        ui.label("");
        let leave_out = project.leave_out_unused_assets_mut();
        ui.checkbox(leave_out, "Leave unused project assets out of packages")
            .on_hover_text(
                "Packages only the project assets that the startup scene and the extra assets \
                 use. Unused engine assets are always left out.",
            );
        ui.end_row();
    });
}

/// A text field with one of `names` per line.
fn extra_assets(ui: &mut Ui, names: &mut Vec<String>) {
    let mut text = names.join("\n");
    ScrollArea::vertical()
        .id_salt("Extra assets")
        .max_height(EXTRA_ASSETS_HEIGHT)
        .show(ui, |ui| {
            let field = TextEdit::multiline(&mut text)
                .id_salt("Extra assets")
                .hint_text("models/die\ncards/")
                .desired_rows(3)
                .desired_width(FIELD_WIDTH);
            let response = ui.add(field).on_hover_text(
                "Assets that only code loads, one per line: an asset's path without its \
                 extension, or a folder's with / at the end. Packages hold them and what they use.",
            );
            if response.changed() {
                *names = lines(&text);
            }
        });
}

/// The lines of `text`, blank ones included, so that joining them gives `text`
/// again while it is typed.
fn lines(text: &str) -> Vec<String> {
    match text {
        "" => Vec::new(),
        _ => text.split('\n').map(Into::into).collect(),
    }
}

/// A choice between no maximum and the usual panorama widths, each with its
/// height. A width the project file has from elsewhere shows as it is.
fn max_sky_width(ui: &mut Ui, width: &mut Option<u32>) {
    let name = |width: Option<u32>| match width {
        None | Some(0) => "No maximum".to_owned(),
        Some(width) => format!("{width} x {}", width / 2),
    };
    ComboBox::from_id_salt("Maximum sky size")
        .selected_text(name(*width))
        .show_ui(ui, |ui| {
            for choice in [None, Some(8192), Some(4096), Some(2048), Some(1024)] {
                ui.selectable_value(width, choice, name(choice));
            }
        })
        .response
        .on_hover_text(
            "Packaging shrinks larger skies to this size, which makes the package smaller and \
             can make them look blurrier. The files in the project stay as they are.",
        );
}

/// A text field showing `hint` while `value` is unset. Emptying it unsets
/// the value.
fn optional_text(ui: &mut Ui, id: &str, value: &mut Option<String>, hint: &str) -> Response {
    let mut text = value.clone().unwrap_or_default();
    let response = ui.add(
        TextEdit::singleline(&mut text)
            .id_salt(id)
            .hint_text(hint)
            .desired_width(FIELD_WIDTH),
    );
    if response.changed() {
        *value = (!text.is_empty()).then_some(text);
    }
    response
}

/// A text field for a path, with a Browse button that sets it to the one
/// `pick` returns.
pub(crate) fn optional_path(
    ui: &mut Ui,
    id: &str,
    value: &mut Option<PathBuf>,
    hint: &str,
    pick: impl FnOnce() -> Option<PathBuf>,
) {
    ui.horizontal(|ui| {
        let mut text = value
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned());
        if optional_text(ui, id, &mut text, hint).changed() {
            *value = text.map(PathBuf::from);
        }
        if ui.button("Browse").clicked() {
            if let Some(path) = pick() {
                *value = Some(path);
            }
        }
    });
}

/// Asks for a file of the kind `name`, with one of `extensions`, starting in
/// the project's folder `root`.
fn pick_file(root: &Path, name: &str, extensions: &[&str]) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_directory(root)
        .add_filter(name, extensions)
        .pick_file()
        .map(|path| project_relative(root, &path))
}

/// `path` as the project file stores it: relative to `root` with forward
/// slashes when it is inside the project, else unchanged.
fn project_relative(root: &Path, path: &Path) -> PathBuf {
    match path.strip_prefix(root) {
        Ok(relative) => relative.to_string_lossy().replace('\\', "/").into(),
        Err(_) => path.to_path_buf(),
    }
}

#[cfg(test)]
mod tests;
