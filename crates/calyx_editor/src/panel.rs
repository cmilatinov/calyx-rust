use calyx_engine::ui::{Element, FocusRequest, Theme, UiContext, UiFrame, UiImage, UiInput};
use egui::{Id, LayerId, Rect, Ui, UiBuilder};
use serde::de::value::StrDeserializer;
use serde::de::IntoDeserializer;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub use self::animator::*;
pub use self::content_browser::*;
pub use self::game::*;
pub use self::inspector::*;
pub use self::profiler::*;
pub use self::scene_hierarchy::*;
pub use self::terminal::*;
pub use self::viewport::*;
use crate::dock::view::{body_rect, PanelElements};
use crate::ui::theme::{self, egui_color};
use crate::ui::{Held, Screen};
use crate::EditorAppState;

mod animator;
mod content_browser;
mod game;
mod inspector;
mod profiler;
mod scene_hierarchy;
mod terminal;
mod viewport;

/// A panel of the dock. It is either a [`Screen`] of the editor's UI library or drawn
/// with egui. A screen can leave a place in it to egui. A panel without a screen gets no
/// call of [`Self::tools`].
pub trait Panel {
    /// The panel as a part of the dock's own elements.
    fn screen(&self) -> Option<&dyn Screen> {
        None
    }

    /// The same screen, to let it act.
    fn screen_mut(&mut self) -> Option<&mut dyn Screen> {
        None
    }

    /// The buttons at the right end of the tab strip while the panel's tab is active, such
    /// as [`theme::tool`]. The screen's `update` gets their clicks.
    fn tools(&self, _theme: &Theme, _state: &EditorAppState) -> Vec<Element> {
        Vec::new()
    }

    /// Where in `frame` egui draws a part of the panel that has a screen, if it does.
    fn egui_place(&self, _frame: &UiFrame) -> Option<Rect> {
        None
    }

    /// Draws the panel in the space `ui` has: all of a panel without a screen, and
    /// [`Self::egui_place`] of one that has a screen.
    fn ui(&mut self, _ui: &mut Ui, _state: &mut EditorAppState) {}
}

/// One of the editor's panels, which a tab of the dock shows. Saved layouts have the
/// names of these variants, so a renamed one is missing from them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PanelId {
    SceneHierarchy,
    Viewport,
    Game,
    Animator,
    Inspector,
    ContentBrowser,
    Terminal,
    Profiler,
}

impl PanelId {
    pub const ALL: [Self; 8] = [
        Self::SceneHierarchy,
        Self::Viewport,
        Self::Game,
        Self::Animator,
        Self::Inspector,
        Self::ContentBrowser,
        Self::Terminal,
        Self::Profiler,
    ];

    /// The panel with this name in a saved layout.
    pub fn from_key(key: &str) -> Option<Self> {
        let key: StrDeserializer<serde::de::value::Error> = key.into_deserializer();
        Self::deserialize(key).ok()
    }

    /// The panel's tab title.
    pub fn name(self) -> &'static str {
        match self {
            Self::SceneHierarchy => "Objects",
            Self::Viewport => "Scene",
            Self::Game => "Game",
            Self::Animator => "Animator",
            Self::Inspector => "Inspector",
            Self::ContentBrowser => "Assets",
            Self::Terminal => "Console",
            Self::Profiler => "Profiler",
        }
    }
}

/// The editor's panels, one field each.
pub struct Panels {
    scene_hierarchy: PanelSceneHierarchy,
    viewport: PanelViewport,
    game: PanelGame,
    animator: PanelAnimator,
    inspector: PanelInspector,
    content_browser: PanelContentBrowser,
    terminal: PanelTerminal,
    profiler: PanelProfiler,
}

impl Panels {
    pub fn new(root_path: impl Into<PathBuf>) -> Self {
        Self {
            scene_hierarchy: PanelSceneHierarchy::default(),
            viewport: PanelViewport::default(),
            game: PanelGame::default(),
            animator: PanelAnimator::default(),
            inspector: PanelInspector::default(),
            content_browser: PanelContentBrowser::new(root_path),
            terminal: PanelTerminal::default(),
            profiler: PanelProfiler::default(),
        }
    }

    fn get(&self, id: PanelId) -> &dyn Panel {
        match id {
            PanelId::SceneHierarchy => &self.scene_hierarchy,
            PanelId::Viewport => &self.viewport,
            PanelId::Game => &self.game,
            PanelId::Animator => &self.animator,
            PanelId::Inspector => &self.inspector,
            PanelId::ContentBrowser => &self.content_browser,
            PanelId::Terminal => &self.terminal,
            PanelId::Profiler => &self.profiler,
        }
    }

    fn get_mut(&mut self, id: PanelId) -> &mut dyn Panel {
        match id {
            PanelId::SceneHierarchy => &mut self.scene_hierarchy,
            PanelId::Viewport => &mut self.viewport,
            PanelId::Game => &mut self.game,
            PanelId::Animator => &mut self.animator,
            PanelId::Inspector => &mut self.inspector,
            PanelId::ContentBrowser => &mut self.content_browser,
            PanelId::Terminal => &mut self.terminal,
            PanelId::Profiler => &mut self.profiler,
        }
    }

    /// Gets the screens of the panels in front ready for the frame.
    pub(crate) fn prepare(&mut self, input: &mut UiInput, held: Held, state: &mut EditorAppState) {
        for id in state.view.layouts.dock().shown() {
            if let Some(screen) = self.get_mut(id).screen_mut() {
                calyx_engine::profile_scope!("Panel", id.name());
                screen.prepare(input, held, state);
            }
        }
    }

    /// The elements of the panel `id`, or `None` when egui draws it.
    pub(crate) fn build(
        &self,
        id: PanelId,
        ui: &UiContext,
        theme: &Theme,
        state: &EditorAppState,
    ) -> Option<PanelElements> {
        let panel = self.get(id);
        let screen = panel.screen()?;
        calyx_engine::profile_scope!("Panel", id.name());
        Some(PanelElements {
            content: screen.build(ui, theme, state),
            tools: panel.tools(theme, state),
        })
    }

    /// Lets the open screens act on what the user did.
    pub(crate) fn update(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        for (id, _) in shown(frame) {
            if let Some(screen) = self.get_mut(id).screen_mut() {
                calyx_engine::profile_scope!("Panel", id.name());
                screen.update(frame, state);
            }
        }
    }

    /// The texture of the image `key` of a panel's screen.
    pub(crate) fn image(&mut self, key: &str, state: &mut EditorAppState) -> Option<UiImage> {
        let mut panels = PanelId::ALL.into_iter();
        panels.find_map(|id| self.get_mut(id).screen_mut()?.image(key, state))
    }

    /// Where a panel's screen wants keyboard focus to go.
    pub(crate) fn take_focus_request(&mut self) -> Option<FocusRequest> {
        let mut panels = PanelId::ALL.into_iter();
        panels.find_map(|id| self.get_mut(id).screen_mut()?.take_focus_request())
    }

    /// Draws what egui draws of the panels where `frame` has room for them, and returns their
    /// places.
    pub(crate) fn show_egui(
        &mut self,
        ctx: &egui::Context,
        frame: &UiFrame,
        state: &mut EditorAppState,
    ) -> Vec<Rect> {
        let mut places = Vec::new();
        for (id, rect) in shown(frame) {
            let panel = self.get_mut(id);
            let rect = match panel.screen() {
                Some(_) => panel.egui_place(frame).map(|place| place.intersect(rect)),
                None => Some(rect),
            };
            let Some(rect) = rect.filter(|rect| rect.is_positive()) else {
                continue;
            };
            calyx_engine::profile_scope!("Panel", id.name());
            places.push(rect);
            // The id does not depend on the place, so that a panel keeps its state when
            // it moves.
            let place = UiBuilder::new()
                .layer_id(LayerId::background())
                .max_rect(rect);
            let mut ui = Ui::new(ctx.clone(), Id::new(("panel", id.name())), place);
            ui.set_clip_rect(rect);
            ui.visuals_mut().panel_fill = egui_color(theme::theme().colors.surface.color);
            panel.ui(&mut ui, state);
        }
        places
    }
}

/// The panels that `frame` shows, with the space of their content.
fn shown(frame: &UiFrame) -> impl Iterator<Item = (PanelId, Rect)> + '_ {
    let shown = |id: PanelId| Some((id, body_rect(frame, id)?));
    PanelId::ALL.into_iter().filter_map(shown)
}
