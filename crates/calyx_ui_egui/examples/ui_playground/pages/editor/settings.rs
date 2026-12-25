//! The settings of the project, in a dialog with a page for each subject.

use calyx_ui::{
    column, radio_button, row, text, AlignItems, Border, CornerRadius, Dialog, EdgeInsets, Element,
    JustifyContent, Theme, UiCursor, UiFrame, UiLength, UiSize,
};

use crate::combobox::{Choice, Comboboxes};
use crate::design::{
    action, caption, check_box, hairline, option_room, row_look, title, CANVAS, CONTROL_HEIGHT,
    DIALOG_MOTION,
};
use crate::fields::{Fields, Number};
use crate::pages::Held;

const ID: &str = "settings";
const PAGES: [&str; 4] = ["Project", "Window", "Package", "Editor"];
const CANCEL: &str = "settings-cancel";
const SAVE: &str = "settings-save";
const PACKAGE: &str = "settings-package";
const BROWSE_ICON: &str = "settings-browse-icon";
const BROWSE_OUTPUT: &str = "settings-browse-output";
const REBUILD: &str = "settings-rebuild";
const RELEASE: &str = "settings-release";
const DEBUG: &str = "settings-debug";
const UNUSED: &str = "settings-unused";
const ZIP: &str = "settings-zip";
const SCENE: &str = "settings-scene";
const SKY: &str = "settings-sky";
const ICON: &str = "settings-icon";
const OUTPUT: &str = "settings-output";

const SCENES: [Choice; 2] = [
    Choice {
        hint: "showcase/main",
        ..Choice::new("showcase")
    },
    Choice {
        hint: "game/scenes",
        ..Choice::new("arena")
    },
];
const SKIES: [Choice; 5] = [
    Choice::new("No maximum"),
    Choice::new("8192 x 4096"),
    Choice::new("4096 x 2048"),
    Choice::new("2048 x 1024"),
    Choice::new("1024 x 512"),
];

const SIZE: UiSize = UiSize::new(820.0, 560.0);
const NAVIGATION_WIDTH: f32 = 184.0;
const NAME_WIDTH: f32 = 150.0;
/// The height of the buttons at the end, which are a little higher than others.
const ANSWER_HEIGHT: f32 = 32.0;

#[derive(Clone)]
pub struct Settings {
    page: &'static str,
    fields: Fields,
    scene: &'static str,
    sky: &'static str,
    is_release: bool,
    leaves_out_unused: bool,
    creates_zip: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            page: PAGES[0],
            fields: Fields::default(),
            scene: SCENES[0].name,
            sky: SKIES[0].name,
            is_release: true,
            leaves_out_unused: true,
            creates_zip: false,
        }
    }
}

/// How the player left the settings, or what they started from there.
pub enum Answer {
    Cancel,
    Save,
    Package,
    Rebuild,
}

fn page_id(page: &str) -> String {
    format!("settings-page:{page}")
}

/// The width and the height of the player window.
fn window_size() -> [Number; 2] {
    [("settings-width", "1280"), ("settings-height", "720")]
        .map(|(id, start)| Number::new(id, start, 1.0).at_least(1.0))
}

impl Settings {
    pub fn hold(&mut self, held: Held) {
        self.fields.hold(held);
    }

    pub fn take_focus(&mut self) -> Option<String> {
        self.fields.take_focus()
    }

    /// The dialog in a view of size `view`.
    pub fn build(&self, theme: &Theme, lists: &Comboboxes, view: UiSize) -> Element {
        let spacing = theme.spacing;
        let pages = PAGES.map(|page| {
            row()
                .id(page_id(page))
                .cursor(UiCursor::Hand)
                .look(row_look(theme))
                .selected(page == self.page)
                .width(UiLength::Fill)
                .height(UiLength::Px(ANSWER_HEIGHT))
                .padding(EdgeInsets::symmetric(10.0, 0.0))
                .align_items(AlignItems::Center)
                .radius(CornerRadius::all(theme.corners.sm))
                .child(text(page))
        });
        let navigation = column()
            .width(UiLength::Px(NAVIGATION_WIDTH))
            .height(UiLength::Fill)
            .flex_shrink(0.0)
            .padding(EdgeInsets::symmetric(10.0, 14.0))
            .gap(3.0)
            .background(CANVAS)
            .radius(CornerRadius {
                top_left: theme.corners.lg - 1.0,
                ..CornerRadius::none()
            })
            .child(title(theme, "Settings").margin(EdgeInsets {
                left: 10.0,
                bottom: 10.0,
                ..EdgeInsets::ZERO
            }))
            .children(pages);
        let content = column()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .padding(EdgeInsets::symmetric(24.0, 20.0))
            .gap(spacing.lg)
            .child(
                text(self.page)
                    .text_style(theme.text.display)
                    .margin(EdgeInsets {
                        bottom: spacing.sm,
                        ..EdgeInsets::ZERO
                    }),
            )
            .children(self.lines(theme, lists));
        let answer = |id: &str, name: &str| {
            action(theme, name)
                .id(id)
                .height(UiLength::Px(ANSWER_HEIGHT))
                .padding(EdgeInsets::symmetric(14.0, 0.0))
        };
        let package = (self.page == "Package").then(|| answer(PACKAGE, "Save and package"));
        let answers = row()
            .width(UiLength::Fill)
            .padding(EdgeInsets::symmetric(spacing.xl, spacing.lg))
            .gap(spacing.md)
            .justify_content(JustifyContent::End)
            .children(package)
            .child(calyx_ui::spacer())
            .children([
                answer(CANCEL, "Cancel"),
                answer(SAVE, "Save")
                    .look(theme.buttons.primary)
                    .font(theme.text.title.font)
                    .padding(EdgeInsets::symmetric(spacing.xl, 0.0)),
            ]);
        let margin = 2.0 * spacing.lg;
        Dialog::new(ID)
            .build()
            .enter(DIALOG_MOTION)
            .leave(DIALOG_MOTION)
            .width(UiLength::Px(SIZE.width.min(view.width - margin)))
            .height(UiLength::Px(SIZE.height.min(view.height - margin)))
            .padding(EdgeInsets::all(theme.borders.thin))
            .gap(0.0)
            .radius(CornerRadius::all(theme.corners.lg))
            .border(Border::solid(theme.dialog.border, theme.borders.thin))
            .children([
                row()
                    .width(UiLength::Fill)
                    .height(UiLength::Fill)
                    .children([navigation, content]),
                hairline(theme),
                answers,
            ])
    }

    fn lines(&self, theme: &Theme, lists: &Comboboxes) -> Vec<Element> {
        let line = |name: &str, controls: Vec<Element>, note: &str| {
            let note = (!note.is_empty())
                .then(|| caption(theme, note).width(UiLength::Fill).text_wrap(true));
            row().width(UiLength::Fill).gap(theme.spacing.xl).children([
                text(name)
                    .width(UiLength::Px(NAME_WIDTH))
                    .height(UiLength::Px(CONTROL_HEIGHT))
                    .flex_shrink(0.0)
                    .text_anchor(calyx_ui::Anchor::CenterLeft),
                column()
                    .width(UiLength::Fill)
                    .gap(5.0)
                    .child(
                        row()
                            .width(UiLength::Fill)
                            .gap(theme.spacing.sm)
                            .align_items(AlignItems::Center)
                            .children(controls),
                    )
                    .children(note),
            ])
        };
        let field = |id: &str, start: &str, hint: &str| self.fields.text(theme, id, start, hint);
        let press = |id: &str, name: &str| action(theme, name).id(id).flex_shrink(0.0);
        let option = |id: &str, option: Element| {
            option_room(theme, option)
                .id(id)
                .height(UiLength::Px(CONTROL_HEIGHT))
        };
        let gap = || calyx_ui::sized_box().width(UiLength::Px(theme.spacing.lg));
        match self.page {
            "Project" => vec![
                line(
                    "Startup scene",
                    vec![lists.field(theme, SCENE, &SCENES, self.scene)],
                    "",
                ),
                line("Title", vec![field("settings-title", "", "sandbox")], ""),
                line(
                    "Icon",
                    vec![field(ICON, "", "Calyx icon"), press(BROWSE_ICON, "Browse")],
                    "",
                ),
            ],
            "Window" => vec![line(
                "Size",
                vec![
                    self.fields
                        .number(theme, &window_size()[0])
                        .flex_basis(UiLength::Px(0.0)),
                    self.fields
                        .number(theme, &window_size()[1])
                        .flex_basis(UiLength::Px(0.0)),
                ],
                "Width and height of the player window.",
            )],
            "Package" => vec![
                line(
                    "Executable name",
                    vec![field("settings-executable", "", "sandbox")],
                    "",
                ),
                line(
                    "Output folder",
                    vec![
                        field(OUTPUT, "", "Inside the project"),
                        press(BROWSE_OUTPUT, "Browse"),
                    ],
                    "",
                ),
                line(
                    "Build",
                    vec![
                        option(RELEASE, radio_button("Release", self.is_release)),
                        gap(),
                        option(DEBUG, radio_button("Debug", !self.is_release)),
                    ],
                    "",
                ),
                line(
                    "Maximum sky size",
                    vec![lists.field(theme, SKY, &SKIES, self.sky)],
                    "Shrinks larger skies in the package. Project files stay as they are.",
                ),
                line(
                    "Contents",
                    vec![
                        option(
                            UNUSED,
                            check_box("Leave out unused assets", self.leaves_out_unused),
                        ),
                        gap(),
                        option(ZIP, check_box("Create zip", self.creates_zip)),
                    ],
                    "",
                ),
            ],
            _ => vec![line(
                "Thumbnail cache",
                vec![press(REBUILD, "Rebuild thumbnails")],
                "Renders every asset thumbnail again.",
            )],
        }
    }

    pub fn update(&mut self, frame: &UiFrame, lists: &mut Comboboxes) -> Option<Answer> {
        self.fields.update(frame);
        for number in &window_size() {
            self.fields.update_number(frame, number);
        }
        for page in PAGES {
            if frame.clicked(page_id(page)) {
                self.page = page;
            }
        }
        if let Some(scene) = lists.update(frame, SCENE, &SCENES, self.scene) {
            self.scene = scene;
        }
        if let Some(sky) = lists.update(frame, SKY, &SKIES, self.sky) {
            self.sky = sky;
        }
        if frame.clicked(BROWSE_ICON) {
            self.fields.set(ICON, "textures/tank_icon");
        }
        if frame.clicked(BROWSE_OUTPUT) {
            self.fields.set(OUTPUT, "builds/sandbox");
        }
        self.is_release = (self.is_release || frame.clicked(RELEASE)) && !frame.clicked(DEBUG);
        self.leaves_out_unused ^= frame.clicked(UNUSED);
        self.creates_zip ^= frame.clicked(ZIP);
        if frame.clicked(CANCEL) || frame.close_requested(ID) {
            Some(Answer::Cancel)
        } else if frame.clicked(SAVE) {
            Some(Answer::Save)
        } else if frame.clicked(PACKAGE) {
            Some(Answer::Package)
        } else {
            frame.clicked(REBUILD).then_some(Answer::Rebuild)
        }
    }
}
