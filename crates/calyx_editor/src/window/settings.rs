//! The settings dialog: the project's settings, how to package the game and what belongs
//! to the editor, each on a page of its own.
//!
//! The fields edit a copy of the project, which Save writes to the project's file whole.

use std::path::{Path, PathBuf};

use calyx_engine::ui::{
    column, radio_button, row, sized_box, spacer, text, AlignItems, Anchor, Border, Combobox,
    CornerRadius, Dialog, EdgeInsets, Element, FocusRequest, ListOption, NumberField, OptionList,
    ScrollArea, Slider, TextField, Theme, UiContext, UiCursor, UiFrame, UiLength, UiSize,
};
use calyx_project::package::BuildKind;
use calyx_project::Project;

use self::package::package_status;
use crate::actions::{EditorAction, SettingsAnswer, SettingsPage};
use crate::options::{OptionsFile, VSYNC_OFF_OPTION};
use crate::packaging::{default_output_in_project, PackageOptions, Packaging, Run};
use crate::session::EditorSession;
use crate::ui::theme::{
    action, caption, check_box, field, hairline, option_room, row_look, title, tool, ANSWER_HEIGHT,
    ANSWER_MARGIN, CANVAS, CONTROL_HEIGHT, DIALOG_MARGIN, DIALOG_MOTION, NOTE_GAP, PAGES_GAP,
    PAGES_WIDTH, PAGE_MARGIN, PANEL_MARGIN, PERCENT_WIDTH, POPUP_MOTION, ROW_MARGIN, SETTINGS_SIZE,
    SETTING_NAME_WIDTH,
};
use crate::ui::Screen;
use crate::EditorAppState;

mod package;

const ID: &str = "settings";
const CONTENT: &str = "settings/content";
const SCENE: &str = "settings/scene";
const TITLE: &str = "settings/title";
const ICON: &str = "settings/icon";
const BROWSE_ICON: &str = "settings/browse-icon";
const WIDTH: &str = "settings/width";
const HEIGHT: &str = "settings/height";
const EXECUTABLE: &str = "settings/executable";
const OUTPUT: &str = "settings/output";
const BROWSE_OUTPUT: &str = "settings/browse-output";
const RELEASE: &str = "settings/release";
const DEBUG: &str = "settings/debug";
const PLATFORM: &str = "settings/platform";
const SKY: &str = "settings/sky";
const ADD_EXTRA: &str = "settings/add-extra";
const UNUSED: &str = "settings/unused";
const ZIP: &str = "settings/zip";
const VSYNC: &str = "settings/vsync";
const REBUILD: &str = "settings/rebuild";
const PACKAGE: &str = "settings/package";
const CANCEL: &str = "settings/cancel";
const SAVE: &str = "settings/save";
const VOLUMES: [(&str, &str); 4] = [
    ("settings/master", "Master volume"),
    ("settings/music", "Music volume"),
    ("settings/effects", "Effects volume"),
    ("settings/ui", "UI volume"),
];

const PAGES: [(SettingsPage, &str, &str); 4] = [
    (SettingsPage::Project, "settings/page-project", "Project"),
    (SettingsPage::Window, "settings/page-window", "Window"),
    (SettingsPage::Package, "settings/page-package", "Package"),
    (SettingsPage::Editor, "settings/page-editor", "Editor"),
];

/// The widths a sky can be shrunk to, after no maximum.
const SKY_WIDTHS: [Option<u32>; 5] = [None, Some(8192), Some(4096), Some(2048), Some(1024)];
const LARGEST_WINDOW: f64 = 16384.0;

/// The dialog, and the package made from it, which goes on while it is closed.
pub(super) struct Settings {
    /// The size of the editor's window.
    pub(super) window: UiSize,
    packaging: Packaging,
    /// Whether the editor's next start opens its window without vertical sync.
    vsync_off: bool,
    /// The fields, while the dialog is open.
    form: Option<Form>,
    focus: Option<FocusRequest>,
}

/// The edits until they are saved.
struct Form {
    page: SettingsPage,
    project: Project,
    options: PackageOptions,
    create_zip: bool,
    vsync_off: bool,
    scenes: Vec<SceneChoice>,
    /// The combobox whose list is open.
    open_list: Option<&'static str>,
    /// Why the last save failed.
    error: Option<String>,
}

/// A scene of the project.
struct SceneChoice {
    /// Its file as the project file stores it.
    file: String,
    path: PathBuf,
}

impl SceneChoice {
    fn name(&self) -> &str {
        let name = self.file.rsplit('/').next().unwrap_or(&self.file);
        name.strip_suffix(".cxscene").unwrap_or(name)
    }

    fn folder(&self) -> &str {
        self.file.rsplit_once('/').map_or("", |(folder, _)| folder)
    }
}

fn list_id(id: &str) -> String {
    format!("{id}/list")
}

fn extra_id(index: usize) -> String {
    format!("settings/extra-{index}")
}

fn remove_extra_id(index: usize) -> String {
    format!("settings/remove-extra-{index}")
}

/// What an edited text sets: nothing when it is empty.
fn unless_empty(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

/// `path` as the project file stores it: relative to `root` with forward
/// slashes when it is inside the project, else unchanged.
fn project_relative(root: &Path, path: &Path) -> PathBuf {
    match path.strip_prefix(root) {
        Ok(relative) => relative.to_string_lossy().replace('\\', "/").into(),
        Err(_) => path.to_path_buf(),
    }
}

fn sky_name(width: Option<u32>) -> String {
    match width {
        None | Some(0) => "No maximum".to_owned(),
        Some(width) => format!("{width} x {}", width / 2),
    }
}

/// The scenes in the assets of `project`.
fn project_scenes(session: &EditorSession, project: &Project) -> Vec<SceneChoice> {
    let assets = session.game.registries.assets();
    let mut found = Vec::new();
    if let Some(scene) = assets.asset_type_uuid_from_ext("cxscene") {
        assets.search_assets("", Some(scene), &mut found);
    }
    let root = project.root_directory();
    let mut scenes: Vec<_> = found
        .into_iter()
        .filter_map(|meta| meta.path)
        .filter(|path| path.starts_with(root))
        .map(|path| SceneChoice {
            file: project_relative(root, &path).to_string_lossy().into(),
            path,
        })
        .collect();
    scenes.sort_by(|a, b| (a.name(), &a.file).cmp(&(b.name(), &b.file)));
    scenes
}

impl Form {
    /// The scene of the list that the project starts on.
    fn startup_scene(&self) -> Option<&SceneChoice> {
        let path = self.project.startup_scene_path()?;
        self.scenes.iter().find(|scene| scene.path == path)
    }

    fn volumes(&mut self) -> [&mut u8; 4] {
        let volume = self.project.volume_mut();
        [
            &mut volume.master,
            &mut volume.music,
            &mut volume.effects,
            &mut volume.ui,
        ]
    }

    /// A combobox that shows `label` and opens `options`.
    fn combobox(
        &self,
        ui: &UiContext,
        id: &'static str,
        label: &str,
        options: impl FnOnce() -> Vec<ListOption>,
        chosen: &str,
    ) -> Element {
        let list = (self.open_list == Some(id)).then(|| {
            OptionList::new(list_id(id))
                .options(options())
                .chosen([chosen])
                .row_height(CONTROL_HEIGHT)
                .build(ui)
                .enter(POPUP_MOTION)
                .leave(POPUP_MOTION)
        });
        let combobox = Combobox::new(id, label).placeholder("None").build();
        field(ui.theme(), combobox).children(list)
    }

    fn project_page(&self, ui: &UiContext) -> Vec<Element> {
        let theme = ui.theme();
        let window = self.project.window();
        let scene = self.startup_scene();
        // The file may name a scene that is not there.
        let missing = self.project.startup_scene_path();
        let missing = missing.map(|path| {
            let root = self.project.root_directory();
            project_relative(root, &path).to_string_lossy().into_owned()
        });
        let label = scene.map(SceneChoice::name).or(missing.as_deref());
        let scenes = || {
            let none = ListOption::new("", "None");
            let scenes = self.scenes.iter().map(|scene| {
                ListOption::new(scene.file.as_str(), scene.name()).hint(scene.folder())
            });
            std::iter::once(none).chain(scenes).collect()
        };
        let chosen = scene.map_or("", |scene| scene.file.as_str());
        let icon = window.icon.as_deref().map(Path::to_string_lossy);
        let volume = &self.project.runtime().volume;
        let volumes = [volume.master, volume.music, volume.effects, volume.ui];
        let volumes = VOLUMES.iter().zip(volumes).map(|((id, name), percent)| {
            let slider = Slider::new(*id, percent.into(), 0.0..=100.0)
                .step(1.0)
                .build()
                .width(UiLength::Fill)
                .height(UiLength::Px(CONTROL_HEIGHT));
            let value = text(format!("{percent}%"))
                .width(UiLength::Px(PERCENT_WIDTH))
                .flex_shrink(0.0)
                .text_anchor(Anchor::CenterRight);
            line(theme, name, [slider, value], "")
        });
        [
            line(
                theme,
                "Startup scene",
                [self.combobox(ui, SCENE, label.unwrap_or(""), scenes, chosen)],
                "",
            ),
            line(
                theme,
                "Title",
                [text_field(
                    theme,
                    TITLE,
                    window.title.as_deref(),
                    self.project.name(),
                )],
                "",
            ),
            line(
                theme,
                "Icon",
                [
                    text_field(theme, ICON, icon.as_deref(), "Calyx icon"),
                    press(theme, BROWSE_ICON, "Browse"),
                ],
                "",
            ),
        ]
        .into_iter()
        .chain(volumes)
        .collect()
    }

    fn window_page(&self, theme: &Theme) -> Vec<Element> {
        let window = self.project.window();
        let sizes = [(WIDTH, window.width, "W"), (HEIGHT, window.height, "H")];
        let sizes = sizes.map(|(id, size, name)| {
            let number = NumberField::new(id, size.into())
                .range(1.0..=LARGEST_WINDOW)
                .leading(caption(theme, name))
                .build();
            field(theme, number).flex_basis(UiLength::Px(0.0))
        });
        let note = "Width and height of the player window.";
        vec![line(theme, "Size", sizes, note)]
    }

    fn package_page(&self, ui: &UiContext, is_running: bool) -> Vec<Element> {
        let theme = ui.theme();
        let project = &self.project;
        let mut unnamed = project.clone();
        let executable = unnamed.executable_name_mut().take();
        let output = self.options.output.as_deref().map(Path::to_string_lossy);
        let default_output = default_output_in_project(project, self.options.build);
        let build = |id: &str, name: &str, build| {
            option(theme, id, radio_button(name, self.options.build == build)).disabled(is_running)
        };
        let sky = project.max_sky_width();
        let skies = || {
            let name = |width: &Option<u32>| ListOption::new(sky_name(*width), sky_name(*width));
            SKY_WIDTHS.iter().map(name).collect()
        };
        let remove = |index| tool(theme, "close").id(remove_extra_id(index));
        let extras = project.extra_assets().iter().enumerate();
        let extras = extras.map(|(index, name)| {
            row().width(UiLength::Fill).gap(theme.spacing.sm).children([
                text_field(theme, &extra_id(index), Some(name), "models/die or cards/"),
                remove(index),
            ])
        });
        let extras = column()
            .width(UiLength::Fill)
            .align_items(AlignItems::Start)
            .gap(theme.spacing.sm)
            .children(extras)
            .child(press(theme, ADD_EXTRA, "Add asset"));
        let gap = || sized_box().width(UiLength::Px(theme.spacing.lg));
        vec![
            line(
                theme,
                "Executable name",
                [text_field(
                    theme,
                    EXECUTABLE,
                    executable.as_deref(),
                    &unnamed.executable_name(),
                )],
                "",
            ),
            line(
                theme,
                "Output folder",
                [
                    text_field(theme, OUTPUT, output.as_deref(), &default_output)
                        .disabled(is_running),
                    press(theme, BROWSE_OUTPUT, "Browse").disabled(is_running),
                ],
                "",
            ),
            line(
                theme,
                "Build",
                [
                    build(RELEASE, "Release", BuildKind::Release),
                    gap(),
                    build(DEBUG, "Debug", BuildKind::Debug),
                ],
                "A debug build has a console and logs more.",
            ),
            line(
                theme,
                "Target platform",
                [field(theme, Combobox::new(PLATFORM, "Windows").build()).disabled(true)],
                "",
            ),
            line(
                theme,
                "Maximum sky size",
                [self.combobox(ui, SKY, &sky_name(sky), skies, &sky_name(sky))],
                "Shrinks larger skies in the package. Project files stay as they are.",
            ),
            line(
                theme,
                "Extra assets",
                [extras],
                "Assets that only code loads: a path without its extension, or a folder \
                 with / at the end.",
            ),
            line(
                theme,
                "Contents",
                [
                    option(
                        theme,
                        UNUSED,
                        check_box("Leave out unused assets", project.leave_out_unused_assets()),
                    ),
                    gap(),
                    option(theme, ZIP, check_box("Create zip", self.create_zip))
                        .disabled(is_running),
                ],
                "",
            ),
        ]
    }

    fn update(&mut self, frame: &UiFrame) {
        for (page, id, _) in PAGES {
            if frame.clicked(id) {
                self.page = page;
            }
        }
        for id in [SCENE, SKY] {
            if frame.clicked(id) {
                self.open_list = Some(id);
            }
            if frame.close_requested(list_id(id)) {
                self.open_list = None;
            }
        }
        if let Some(file) = frame.picked(list_id(SCENE)) {
            *self.project.startup_scene_mut() = unless_empty(file).map(PathBuf::from);
        }
        if let Some(name) = frame.picked(list_id(SKY)) {
            let width = SKY_WIDTHS
                .into_iter()
                .find(|width| sky_name(*width) == name);
            *self.project.max_sky_width_mut() = width.flatten();
        }
        if let Some(title) = frame.text(TITLE) {
            self.project.window_mut().title = unless_empty(title);
        }
        if let Some(icon) = frame.text(ICON) {
            self.project.window_mut().icon = unless_empty(icon).map(PathBuf::from);
        }
        if let Some(name) = frame.text(EXECUTABLE) {
            *self.project.executable_name_mut() = unless_empty(name);
        }
        if let Some(output) = frame.text(OUTPUT) {
            self.options.output = unless_empty(output).map(PathBuf::from);
        }
        if let Some(width) = frame.number(WIDTH) {
            self.project.window_mut().width = width as u32;
        }
        if let Some(height) = frame.number(HEIGHT) {
            self.project.window_mut().height = height as u32;
        }
        for ((id, _), percent) in VOLUMES.iter().zip(self.volumes()) {
            if let Some(value) = frame.slider(*id) {
                *percent = value.round() as u8;
            }
        }
        if frame.clicked(RELEASE) {
            self.options.build = BuildKind::Release;
        }
        if frame.clicked(DEBUG) {
            self.options.build = BuildKind::Debug;
        }
        *self.project.leave_out_unused_assets_mut() ^= frame.clicked(UNUSED);
        self.create_zip ^= frame.clicked(ZIP);
        self.vsync_off ^= frame.clicked(VSYNC);
        let extras = self.project.extra_assets_mut();
        for (index, name) in extras.iter_mut().enumerate() {
            if let Some(text) = frame.text(extra_id(index)) {
                *name = text.to_owned();
            }
        }
        if let Some(index) = (0..extras.len()).find(|index| frame.clicked(remove_extra_id(*index)))
        {
            extras.remove(index);
        }
    }
}

/// The controls of a setting after its name, over a note.
fn line(
    theme: &Theme,
    name: &str,
    controls: impl IntoIterator<Item = Element>,
    note: &str,
) -> Element {
    let name = text(name)
        .width(UiLength::Px(SETTING_NAME_WIDTH))
        .height(UiLength::Px(CONTROL_HEIGHT))
        .flex_shrink(0.0)
        .text_anchor(Anchor::CenterLeft);
    let note =
        (!note.is_empty()).then(|| caption(theme, note).width(UiLength::Fill).text_wrap(true));
    let controls = row()
        .width(UiLength::Fill)
        .gap(theme.spacing.sm)
        .align_items(AlignItems::Center)
        .children(controls);
    let controls = column()
        .width(UiLength::Fill)
        .gap(NOTE_GAP)
        .child(controls)
        .children(note);
    row()
        .width(UiLength::Fill)
        .flex_shrink(0.0)
        .gap(theme.spacing.xl)
        .children([name, controls])
}

fn text_field(theme: &Theme, id: &str, value: Option<&str>, placeholder: &str) -> Element {
    let text = TextField::new(id, value.unwrap_or(""));
    field(theme, text.placeholder(placeholder).build())
}

fn press(theme: &Theme, id: &str, name: &str) -> Element {
    action(theme, name).id(id).flex_shrink(0.0)
}

fn option(theme: &Theme, id: &str, option: Element) -> Element {
    option_room(theme, option)
        .id(id)
        .height(UiLength::Px(CONTROL_HEIGHT))
}

impl Settings {
    /// The closed dialog of the project of `session`, with the `options` for it.
    pub(super) fn new(
        options: &mut OptionsFile,
        storage: Option<&dyn eframe::Storage>,
        session: &EditorSession,
    ) -> Self {
        Self {
            window: SETTINGS_SIZE,
            packaging: Packaging::new(options, storage, session.project.current_project()),
            vsync_off: options.read(VSYNC_OFF_OPTION, storage),
            form: None,
            focus: None,
        }
    }

    pub(super) fn store_options(&self, options: &mut OptionsFile) {
        self.packaging.store_options(options);
        options.store(VSYNC_OFF_OPTION, &self.vsync_off);
    }

    /// Opens `page`. A dialog that was closed shows what the project's file holds now,
    /// edits made outside the editor included.
    pub(super) fn open(
        &mut self,
        session: &EditorSession,
        page: SettingsPage,
    ) -> Result<(), String> {
        if let Some(form) = &mut self.form {
            form.page = page;
            return Ok(());
        }
        let root = session
            .project
            .current_project()
            .read()
            .root_directory()
            .clone();
        let project = Project::load(root).map_err(|error| error.to_string())?;
        self.form = Some(Form {
            page,
            scenes: project_scenes(session, &project),
            project,
            options: self.packaging.options.clone(),
            create_zip: self.packaging.create_zip,
            vsync_off: self.vsync_off,
            open_list: None,
            error: None,
        });
        Ok(())
    }

    fn close(&mut self) {
        self.form = None;
        self.packaging.forget_result();
    }

    /// Takes the icon that the user chose, unless the dialog was closed meanwhile.
    pub(super) fn set_icon(&mut self, icon: &Path) {
        if let Some(Form { project, .. }) = &mut self.form {
            let icon = project_relative(project.root_directory(), icon);
            project.window_mut().icon = Some(icon);
        }
    }

    /// Takes the folder that the user chose, unless the dialog was closed meanwhile.
    pub(super) fn set_output(&mut self, folder: PathBuf) {
        if let Some(form) = &mut self.form {
            form.options.output = Some(folder);
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.form.is_some()
    }

    /// Does what a button of the dialog asks for. `picked` is the file of the open scene
    /// if it has none yet.
    pub(super) fn answer(
        &mut self,
        answer: SettingsAnswer,
        session: &mut EditorSession,
        picked: Option<PathBuf>,
    ) {
        let Some(form) = &mut self.form else {
            return;
        };
        match answer {
            SettingsAnswer::Cancel => self.close(),
            SettingsAnswer::Save => {
                let project = session.project.current_project();
                let saved = project.write().save_settings(&form.project);
                match saved {
                    Ok(()) => {
                        self.packaging.options = form.options.clone();
                        self.packaging.create_zip = form.create_zip;
                        self.vsync_off = form.vsync_off;
                        self.close();
                    }
                    Err(error) => {
                        log::error!("Failed to save the project settings: {error}");
                        form.error = Some(error.to_string());
                    }
                }
            }
            SettingsAnswer::Package => {
                form.error = None;
                self.packaging.options = form.options.clone();
                self.packaging.create_zip = form.create_zip;
                self.vsync_off = form.vsync_off;
                self.packaging.package(&form.project, session, picked);
            }
        }
    }

    fn navigation(&self, theme: &Theme, form: &Form) -> Element {
        let pages = PAGES.map(|(page, id, name)| {
            row()
                .id(id)
                .cursor(UiCursor::Hand)
                .look(row_look(theme))
                .selected(page == form.page)
                .width(UiLength::Fill)
                .height(UiLength::Px(ANSWER_HEIGHT))
                .padding(EdgeInsets::symmetric(ROW_MARGIN, 0.0))
                .align_items(AlignItems::Center)
                .radius(CornerRadius::all(theme.corners.sm))
                .child(text(name))
        });
        column()
            .width(UiLength::Px(PAGES_WIDTH))
            .height(UiLength::Fill)
            .flex_shrink(0.0)
            .padding(EdgeInsets::symmetric(ROW_MARGIN, PANEL_MARGIN))
            .gap(PAGES_GAP)
            .background(CANVAS)
            .radius(CornerRadius {
                top_left: theme.corners.lg - theme.borders.thin,
                ..CornerRadius::none()
            })
            .child(title(theme, "Settings").margin(EdgeInsets {
                left: ROW_MARGIN,
                bottom: ROW_MARGIN,
                ..EdgeInsets::ZERO
            }))
            .children(pages)
    }

    fn page(&self, ui: &UiContext, form: &Form) -> Element {
        let theme = ui.theme();
        let (name, lines) = match form.page {
            SettingsPage::Project => ("Project", form.project_page(ui)),
            SettingsPage::Window => ("Window", form.window_page(theme)),
            SettingsPage::Package => {
                let is_running = self.packaging.is_running();
                ("Package", form.package_page(ui, is_running))
            }
            SettingsPage::Editor => {
                let vsync = check_box("Wait for the display", !form.vsync_off);
                let vsync = option(theme, VSYNC, vsync);
                let vsync_note = "Without it the editor draws as many frames as it can. They come \
                                  at more even times, but take more GPU power and can tear. A \
                                  change counts from the next start of the editor.";
                let rebuild = press(theme, REBUILD, "Rebuild thumbnails");
                let rebuild_note = "Renders every asset thumbnail again.";
                let lines = vec![
                    line(theme, "Vertical sync", [vsync], vsync_note),
                    line(theme, "Thumbnail cache", [rebuild], rebuild_note),
                ];
                ("Editor", lines)
            }
        };
        let heading = text(name)
            .text_style(theme.text.display)
            .margin(EdgeInsets {
                left: PAGE_MARGIN,
                bottom: theme.spacing.sm,
                ..EdgeInsets::ZERO
            });
        // The padding inside the area leaves room for the ring of focus and the bar.
        let lines = column()
            .width(UiLength::Fill)
            .padding(EdgeInsets::symmetric(PAGE_MARGIN, 0.0))
            .gap(theme.spacing.lg)
            .children(lines);
        let area = ScrollArea::new(format!("{CONTENT}-{name}"))
            .build()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .child(lines);
        let status = (form.page == SettingsPage::Package)
            .then(|| package_status(theme, &self.packaging.run))
            .flatten();
        column()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .padding(EdgeInsets::symmetric(0.0, DIALOG_MARGIN))
            .gap(theme.spacing.lg)
            .children([heading, area])
            .children(status.map(|status| {
                row()
                    .width(UiLength::Fill)
                    .flex_shrink(0.0)
                    .padding(EdgeInsets::symmetric(PAGE_MARGIN, 0.0))
                    .child(status)
            }))
    }

    /// The buttons at the end, with why the last save failed or the game cannot be
    /// packaged.
    fn answers(&self, theme: &Theme, form: &Form, state: &EditorAppState) -> Element {
        let answer = |id: &str, name: &str| {
            press(theme, id, name)
                .height(UiLength::Px(ANSWER_HEIGHT))
                .padding(EdgeInsets::symmetric(ANSWER_MARGIN, 0.0))
        };
        let is_package = form.page == SettingsPage::Package;
        let packaging = &self.packaging;
        let blocked = packaging.unavailable_reason(&form.project, &state.session);
        let package =
            is_package.then(|| answer(PACKAGE, "Save and package").disabled(blocked.is_some()));
        let blocked = blocked.filter(|_| is_package && !packaging.is_running());
        let note = match &form.error {
            Some(error) => Some(text(error).text_color(theme.buttons.destructive.resting.text)),
            None => blocked.map(|reason| caption(theme, reason)),
        };
        let has_run = !matches!(packaging.run, Run::None);
        let cancel = if is_package && has_run {
            "Close"
        } else {
            "Cancel"
        };
        row()
            .width(UiLength::Fill)
            .flex_shrink(0.0)
            .padding(EdgeInsets::symmetric(theme.spacing.xl, theme.spacing.lg))
            .gap(theme.spacing.md)
            .align_items(AlignItems::Center)
            .children(package)
            .children(note)
            .child(spacer())
            .children([
                answer(CANCEL, cancel),
                answer(SAVE, "Save")
                    .look(theme.buttons.primary)
                    .font(theme.text.title.font)
                    .padding(EdgeInsets::symmetric(theme.spacing.xl, 0.0)),
            ])
    }

    /// The dialog, while it is open.
    pub(super) fn dialog(&self, ui: &UiContext, state: &EditorAppState) -> Option<Element> {
        let form = self.form.as_ref()?;
        let theme = ui.theme();
        let margin = 2.0 * theme.spacing.lg;
        let parts = row()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .children([self.navigation(theme, form), self.page(ui, form)]);
        let dialog = Dialog::new(ID)
            .build()
            .enter(DIALOG_MOTION)
            .leave(DIALOG_MOTION)
            .width(UiLength::Px(
                SETTINGS_SIZE.width.min(self.window.width - margin),
            ))
            .height(UiLength::Px(
                SETTINGS_SIZE.height.min(self.window.height - margin),
            ))
            .padding(EdgeInsets::all(theme.borders.thin))
            .gap(0.0)
            .radius(CornerRadius::all(theme.corners.lg))
            .border(Border::solid(theme.dialog.border, theme.borders.thin))
            .children([parts, hairline(theme), self.answers(theme, form, state)]);
        Some(dialog)
    }
}

impl Screen for Settings {
    fn build(&self, ui: &UiContext, _theme: &Theme, state: &EditorAppState) -> Element {
        row().children(self.dialog(ui, state))
    }

    fn update(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        self.packaging.poll();
        let Some(form) = &mut self.form else {
            return;
        };
        form.update(frame);
        if frame.clicked(ADD_EXTRA) {
            let extras = form.project.extra_assets_mut();
            self.focus = Some(FocusRequest::Focus(extra_id(extras.len()).into()));
            extras.push(String::new());
        }
        let actions = [
            (CANCEL, EditorAction::AnswerSettings(SettingsAnswer::Cancel)),
            (SAVE, EditorAction::AnswerSettings(SettingsAnswer::Save)),
            (
                PACKAGE,
                EditorAction::AnswerSettings(SettingsAnswer::Package),
            ),
            (BROWSE_ICON, EditorAction::BrowseIcon),
            (BROWSE_OUTPUT, EditorAction::BrowseOutput),
        ];
        for (id, action) in actions {
            if frame.clicked(id) {
                state.request(action);
            }
        }
        if frame.close_requested(ID) {
            state.request(EditorAction::AnswerSettings(SettingsAnswer::Cancel));
        }
        if frame.clicked(REBUILD) {
            state.request(EditorAction::RebuildThumbnails);
        }
        if let Some(action) = package::clicked(frame, &self.packaging.run) {
            state.request(action);
        }
    }

    fn take_focus_request(&mut self) -> Option<FocusRequest> {
        self.focus.take()
    }
}

#[cfg(test)]
mod tests;
