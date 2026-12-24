//! A scene editor made of HUD elements: panels with tabs around a picture of a
//! scene. It is the first page because it uses most of the runtime UI at once.

mod assets;
mod hierarchy;
mod inspector;
mod panels;
mod scene;
mod settings;

use calyx_engine::ui::{
    column, row, sized_box, spacer, stack, text, AlignItems, CornerRadius, EdgeInsets, Element,
    Theme, UiColor, UiFrame, UiLength, UiPoint, UiSize,
};

use super::{Page, PageView};
use crate::combobox::{arrow, Choice, Comboboxes};
use crate::design::{self, icon, quiet, quiet_look, tool, CANVAS, CONTROL_HEIGHT};
use crate::fields::Fields;
use assets::Assets;
use hierarchy::{Hierarchy, Kind};
use inspector::{Asked, Inspector};
use panels::Console;
use scene::Shown;
use settings::{Answer, Settings};

const PLAY: &str = "editor-play";
const STOP: &str = "editor-stop";
const LAYOUT: &str = "editor-layout";
const COMMAND: &str = "editor-command";
const SETTINGS: &str = "editor-settings";
const CREATE_OBJECT: &str = "editor-create-object";
const CREATE_ASSET: &str = "editor-create-asset";

const TAB_STRIP: f32 = 34.0;
/// How long the tank takes to drive down the road and back.
const DRIVE_SECONDS: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Panel {
    Objects,
    Scene,
    Game,
    Animator,
    Assets,
    Console,
    Profiler,
    Inspector,
}

impl Panel {
    fn name(self) -> String {
        format!("{self:?}")
    }

    fn tab_id(self) -> String {
        format!("tab:{self:?}")
    }

    fn search_id(self) -> String {
        format!("find-in:{self:?}")
    }

    fn query_id(self) -> String {
        format!("query:{self:?}")
    }

    /// The width it needs to be of use.
    fn least_width(self) -> f32 {
        match self {
            Self::Objects => 180.0,
            Self::Inspector => 276.0,
            _ => 0.0,
        }
    }
}

/// How the panels share the space: a group of tabs, or parts side by side or
/// under each other with the share of each.
enum Dock {
    Tabs(&'static [Panel]),
    Row(&'static [(f32, Dock)]),
    Column(&'static [(f32, Dock)]),
}

use Panel::{Animator, Console as Log, Game, Inspector as Details, Objects, Profiler, Scene};

const LAYOUTS: [(Choice, Dock); 3] = [
    (
        Choice::new("Default"),
        Dock::Row(&[
            (0.17, Dock::Tabs(&[Objects])),
            (
                0.62,
                Dock::Column(&[
                    (0.7, Dock::Tabs(&[Scene, Game, Animator])),
                    (0.3, Dock::Tabs(&[Panel::Assets, Log, Profiler])),
                ]),
            ),
            (0.21, Dock::Tabs(&[Details])),
        ]),
    ),
    (
        Choice::new("Large scene"),
        Dock::Row(&[
            (
                0.77,
                Dock::Tabs(&[Scene, Game, Animator, Panel::Assets, Log]),
            ),
            (
                0.23,
                Dock::Column(&[(0.4, Dock::Tabs(&[Objects])), (0.6, Dock::Tabs(&[Details]))]),
            ),
        ]),
    ),
    (
        Choice::new("Animation"),
        Dock::Row(&[
            (
                0.78,
                Dock::Column(&[
                    (
                        0.5,
                        Dock::Row(&[(0.5, Dock::Tabs(&[Scene])), (0.5, Dock::Tabs(&[Game]))]),
                    ),
                    (
                        0.5,
                        Dock::Row(&[
                            (0.65, Dock::Tabs(&[Animator])),
                            (0.35, Dock::Tabs(&[Panel::Assets, Log])),
                        ]),
                    ),
                ]),
            ),
            (0.22, Dock::Tabs(&[Details, Objects])),
        ]),
    ),
];

const COMMANDS: [Choice; 9] = [
    Choice::under("Commands", "Play the scene"),
    Choice::under("Commands", "Stop the scene"),
    Choice::under("Commands", "Open the settings"),
    Choice::under("Panels", "Assets"),
    Choice::under("Panels", "Console"),
    Choice::under("Panels", "Profiler"),
    Choice::under("Panels", "Animator"),
    Choice::under("Panels", "Scene"),
    Choice::under("Panels", "Game"),
];
const NEW_OBJECTS: [Choice; 3] = [
    Choice::new("Cube"),
    Choice::new("Light"),
    Choice::new("Camera"),
];

pub struct Editor {
    layout: &'static str,
    /// The panels the player brought to the front, the last one last.
    front: Vec<Panel>,
    lists: Comboboxes,
    fields: Fields,
    hierarchy: Hierarchy,
    inspector: Inspector,
    assets: Assets,
    console: Console,
    settings: Settings,
    /// The settings while the player changes them.
    open_settings: Option<Settings>,
    /// The panel with a search field.
    searched: Option<Panel>,
    /// How long the scene has been playing.
    played: Option<f32>,
    is_saved: bool,
    seconds_per_frame: f32,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            layout: LAYOUTS[0].0.name,
            front: Vec::new(),
            lists: Comboboxes::default(),
            fields: Fields::default(),
            hierarchy: Hierarchy::default(),
            inspector: Inspector::default(),
            assets: Assets::default(),
            console: Console::default(),
            settings: Settings::default(),
            open_settings: None,
            searched: None,
            played: None,
            is_saved: false,
            seconds_per_frame: 1.0 / 60.0,
        }
    }
}

impl Page for Editor {
    fn title(&self) -> &'static str {
        "Editor"
    }

    fn description(&self) -> &'static str {
        "A scene editor made of HUD elements."
    }

    fn theme(&self, view: UiSize) -> Theme {
        Theme {
            // The list of a combobox is a dialog too, and dims nothing.
            dialog_dim: UiColor::TRANSPARENT,
            ..design::theme(view)
        }
    }

    fn heading(&self, theme: &Theme) -> Element {
        let side = 6.0;
        let dot = sized_box()
            .width(UiLength::Px(side))
            .height(UiLength::Px(side))
            .radius(CornerRadius::all(0.5 * side))
            .background(theme.colors.muted.on);
        row()
            .gap(theme.spacing.md)
            .align_items(AlignItems::Center)
            .child(design::strong(theme, "arena"))
            .children((!self.is_saved).then_some(dot))
    }

    fn bar(&self, view: PageView) -> [Element; 2] {
        let theme = view.theme;
        let is_playing = self.played.is_some();
        let (accent, muted) = (theme.colors.primary.color, theme.colors.muted.on);
        let tinted = |icon: &str, color: UiColor| {
            let mut look = quiet_look(theme);
            for state in [
                &mut look.resting,
                &mut look.hovered,
                &mut look.pressed,
                &mut look.focused,
            ] {
                state.text = color;
            }
            tool(theme, icon).look(look)
        };
        let simulation = row().gap(theme.spacing.md).children([
            tinted("play", accent).id(PLAY).selected(is_playing),
            tinted(
                "stop",
                if is_playing {
                    theme.colors.surface.on
                } else {
                    muted
                },
            )
            .id(STOP),
        ]);
        let layout = row()
            .height(UiLength::Px(CONTROL_HEIGHT))
            .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
            .gap(theme.spacing.md)
            .align_items(AlignItems::Center)
            .look(quiet_look(theme))
            .radius(CornerRadius::all(theme.corners.sm))
            .children([quiet(theme, "Layout"), text(self.layout), arrow(theme)]);
        let layouts = LAYOUTS.map(|(choice, _)| choice);
        let layout = self
            .lists
            .attach(theme, layout, LAYOUT, &layouts, self.layout);
        let command = row()
            .width(UiLength::Px(230.0))
            .height(UiLength::Px(CONTROL_HEIGHT))
            .padding(EdgeInsets::symmetric(10.0, 0.0))
            .gap(theme.spacing.md)
            .align_items(AlignItems::Center)
            .look(theme.text_field)
            .radius(CornerRadius::all(theme.corners.sm))
            .children([
                icon("search", 14.0, muted),
                quiet(theme, "Search or run a command"),
            ]);
        let command = self.lists.attach(theme, command, COMMAND, &COMMANDS, "");
        let rate = format!("{:.0} fps", 1.0 / self.seconds_per_frame);
        let tools = row()
            .gap(theme.spacing.md)
            .align_items(AlignItems::Center)
            .children([
                quiet(theme, rate),
                layout,
                command,
                tool(theme, "settings").id(SETTINGS),
            ]);
        [simulation, tools]
    }

    fn build(&self, view: PageView) -> Element {
        let theme = view.theme;
        let (_, dock) = LAYOUTS
            .iter()
            .find(|(choice, _)| choice.name == self.layout)
            .unwrap_or(&LAYOUTS[0]);
        let window = UiSize::new(view.size.width, view.size.height + crate::app::BAR_HEIGHT);
        let settings = self.open_settings.as_ref();
        stack()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .child(self.dock(theme, dock, view.size))
            .children(settings.map(|settings| settings.build(theme, &self.lists, window)))
    }

    fn update(&mut self, frame: &UiFrame) {
        self.fields.update(frame);
        if let Some(settings) = &mut self.open_settings {
            let answer = settings.update(frame, &mut self.lists);
            self.answer(answer);
            return;
        }
        let layouts = LAYOUTS.map(|(choice, _)| choice);
        if let Some(layout) = self.lists.update(frame, LAYOUT, &layouts, self.layout) {
            self.layout = layout;
        }
        let command = self.lists.update(frame, COMMAND, &COMMANDS, "");
        if let Some(panel) = PANELS.iter().find(|panel| Some(&*panel.name()) == command) {
            self.bring_to_front(*panel);
        }
        if frame.clicked(PLAY) || command == Some(COMMANDS[0].name) {
            self.play();
        }
        if frame.clicked(STOP) || command == Some(COMMANDS[1].name) {
            self.stop();
        }
        if frame.clicked(SETTINGS) || command == Some(COMMANDS[2].name) {
            self.open_settings = Some(self.settings.clone());
        }
        for panel in PANELS {
            if frame.clicked(panel.tab_id()) {
                self.bring_to_front(panel);
            }
            if frame.clicked(panel.search_id()) {
                self.fields.set(&panel.query_id(), "");
                self.searched = (self.searched != Some(panel)).then_some(panel);
            }
        }
        let created = self.lists.update(frame, CREATE_OBJECT, &NEW_OBJECTS, "");
        if let Some(name) = created {
            let kind = match name {
                "Light" => Kind::Light,
                "Camera" => Kind::Camera,
                _ => Kind::Solid,
            };
            self.hierarchy.create(name, kind);
            self.is_saved = false;
        }
        let created = self.lists.update(frame, CREATE_ASSET, &assets::NEW, "");
        if let Some(name) = created {
            self.assets.create(name);
        }
        self.assets.update(frame);

        let object = self.hierarchy.selected();
        match self.inspector.update(frame, object, &mut self.lists) {
            Some(Asked::HideObject) => self.hierarchy.toggle_selected(),
            Some(Asked::Added(component)) => {
                self.is_saved = false;
                self.console
                    .log(format!("Added {component} to {}", object.name));
            }
            None => {}
        }
        let query = self.query(Objects).to_owned();
        self.hierarchy.update(frame, &query);
    }

    fn dims(&self) -> bool {
        self.open_settings.is_some()
    }

    fn tick(&mut self, seconds: f32) {
        self.seconds_per_frame += (seconds - self.seconds_per_frame) * 0.05;
        self.played = self.played.map(|played| played + seconds);
    }

    fn take_focus(&mut self) -> Option<String> {
        self.lists.take_focus().or(self.hierarchy.take_focus())
    }
}

const PANELS: [Panel; 8] = [
    Objects,
    Scene,
    Game,
    Animator,
    Panel::Assets,
    Log,
    Profiler,
    Details,
];

impl Editor {
    fn query(&self, panel: Panel) -> &str {
        self.fields.value(&panel.query_id())
    }

    fn bring_to_front(&mut self, panel: Panel) {
        self.front.retain(|front| *front != panel);
        self.front.push(panel);
    }

    fn play(&mut self) {
        if self.played.is_none() {
            self.played = Some(0.0);
            self.console.log("User started scene simulation");
        }
    }

    fn stop(&mut self) {
        if self.played.take().is_some() {
            self.console.log("User stopped scene simulation");
        }
    }

    fn answer(&mut self, answer: Option<Answer>) {
        let line = match answer {
            None => return,
            Some(Answer::Rebuild) => {
                self.console.log("Rebuilt 212 thumbnails");
                return;
            }
            Some(Answer::Cancel) => {
                self.open_settings = None;
                return;
            }
            Some(Answer::Save) => "Saved the project settings",
            Some(Answer::Package) => "Saved the project settings and packaged the game",
        };
        self.settings = self.open_settings.take().unwrap_or_default();
        self.console.log(line);
    }

    fn dock(&self, theme: &Theme, dock: &Dock, size: UiSize) -> Element {
        let line = theme.borders.thin;
        let (parts, is_row) = match dock {
            Dock::Tabs(panels) => return self.group(theme, panels, size),
            Dock::Row(parts) => (parts, true),
            Dock::Column(parts) => (parts, false),
        };
        let gaps = line * (parts.len() - 1) as f32;
        let whole = if is_row { size.width } else { size.height } - gaps;
        let mut lengths: Vec<_> = parts
            .iter()
            .map(|(share, dock)| {
                let least = if is_row { least_width(dock) } else { 0.0 };
                (whole * share).round().max(least)
            })
            .collect();
        // The largest part takes what is left, or gives what the others need.
        let mut largest = 0;
        for index in 1..lengths.len() {
            if lengths[index] > lengths[largest] {
                largest = index;
            }
        }
        lengths[largest] += whole - lengths.iter().sum::<f32>();
        let parts = parts.iter().zip(lengths).map(|((_, dock), length)| {
            let size = if is_row {
                UiSize::new(length, size.height)
            } else {
                UiSize::new(size.width, length)
            };
            self.dock(theme, dock, size)
        });
        let container = if is_row { row() } else { column() };
        container
            .width(UiLength::Px(size.width))
            .height(UiLength::Px(size.height))
            .gap(line)
            .background(theme.colors.border)
            .children(parts)
    }

    fn group(&self, theme: &Theme, panels: &[Panel], size: UiSize) -> Element {
        let in_front = self.front.iter().rev().find(|panel| panels.contains(panel));
        let active = *in_front.unwrap_or(&panels[0]);
        let tabs = panels.iter().map(|&panel| {
            let is_active = panel == active;
            let corner = theme.corners.sm;
            let mut look = quiet_look(theme);
            look.selected = theme.buttons.secondary.resting;
            look.selected.background = theme.colors.surface.color;
            row()
                .id(panel.tab_id())
                .look(look)
                .selected(is_active)
                .height(UiLength::Px(CONTROL_HEIGHT))
                .padding(EdgeInsets {
                    left: 12.0,
                    right: 23.0,
                    ..EdgeInsets::ZERO
                })
                .align_items(AlignItems::Center)
                .radius(CornerRadius {
                    top_left: corner,
                    top_right: corner,
                    ..CornerRadius::none()
                })
                .child(text(panel.name()).text_color(if is_active {
                    theme.colors.surface.on
                } else {
                    theme.colors.muted.on
                }))
        });
        let create = match active {
            Objects => Some((CREATE_OBJECT, &NEW_OBJECTS[..])),
            Panel::Assets => Some((CREATE_ASSET, &assets::NEW[..])),
            _ => None,
        };
        let tools = create.map(|(id, choices)| {
            row()
                .margin(EdgeInsets {
                    top: -3.0,
                    ..EdgeInsets::ZERO
                })
                .children([
                    tool(theme, "search").id(active.search_id()),
                    self.lists
                        .attach(theme, tool(theme, "plus"), id, choices, ""),
                ])
        });
        let strip = row()
            .width(UiLength::Fill)
            .height(UiLength::Px(TAB_STRIP))
            .flex_shrink(0.0)
            .padding(EdgeInsets {
                left: 6.0,
                top: 6.0,
                right: 6.0,
                bottom: 0.0,
            })
            .background(CANVAS)
            .children(tabs)
            .child(spacer())
            .children(tools);
        let search = (self.searched == Some(active)).then(|| {
            let placeholder = format!("Search in {active:?}");
            row()
                .width(UiLength::Fill)
                .padding(EdgeInsets {
                    bottom: 0.0,
                    ..EdgeInsets::all(theme.spacing.md)
                })
                .child(
                    self.fields
                        .text(theme, &active.query_id(), "", &placeholder),
                )
        });
        column()
            .width(UiLength::Px(size.width))
            .height(UiLength::Px(size.height))
            .background(theme.colors.surface.color)
            .child(strip)
            .children(search)
            .child(self.panel(theme, active, size))
    }

    fn panel(&self, theme: &Theme, panel: Panel, size: UiSize) -> Element {
        let content = match panel {
            Objects => self.hierarchy.build(theme, self.query(panel)),
            Scene => scene::arena(self.shown(true)),
            Game => scene::arena(self.shown(false)),
            Animator => panels::animator(theme, self.played.is_some()),
            Panel::Assets => self.assets.build(theme, self.query(panel)),
            Log => self.console.build(theme),
            Profiler => panels::profiler(theme),
            Details => self.inspector.build(
                theme,
                self.hierarchy.selected(),
                &self.fields,
                &self.lists,
                size.width,
            ),
        };
        content.width(UiLength::Fill).height(UiLength::Fill)
    }

    fn shown(&self, is_scene: bool) -> Shown {
        let hides = |name| self.hierarchy.hides(name);
        let along = self.played.unwrap_or(0.0) / DRIVE_SECONDS;
        let is_tank = matches!(
            self.hierarchy.selected().name,
            "Tank" | "Hull" | "Turret" | "Barrel"
        );
        Shown {
            hides_tank: hides("Tank"),
            hides_trees: hides("Trees"),
            hides_crates: hides("Crates"),
            hides_fence: hides("Border"),
            arrows: (is_scene && is_tank).then_some(UiPoint::new(676.0, 276.0)),
            driven: 0.5 - 0.5 * (along * std::f32::consts::TAU).cos(),
        }
    }
}

fn least_width(dock: &Dock) -> f32 {
    match dock {
        Dock::Tabs(panels) => panels
            .iter()
            .map(|panel| panel.least_width())
            .fold(0.0, f32::max),
        Dock::Row(parts) => parts.iter().map(|(_, dock)| least_width(dock)).sum(),
        Dock::Column(parts) => parts
            .iter()
            .map(|(_, dock)| least_width(dock))
            .fold(0.0, f32::max),
    }
}
