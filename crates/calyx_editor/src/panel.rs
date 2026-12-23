use egui::{Ui, WidgetText};
use std::path::PathBuf;

pub use self::animator::*;
pub use self::content_browser::*;
pub use self::game::*;
pub use self::inspector::*;
pub use self::profiler::*;
pub use self::scene_hierarchy::*;
pub use self::terminal::*;
pub use self::viewport::*;
use crate::widgets::{TabDesc, TabWidget};
use crate::EditorAppState;
use egui::{Id, InnerResponse, Response};
use egui_tiles::{SimplificationOptions, TabState, Tile, TileId, Tiles, UiResponse};

mod animator;
mod content_browser;
mod game;
mod inspector;
mod profiler;
mod scene_hierarchy;
mod terminal;
mod viewport;

pub trait Panel {
    fn icon(&self) -> Option<&'static re_ui::Icon> {
        None
    }
    fn ui(&mut self, ui: &mut Ui, state: &mut EditorAppState);
}

/// One of the editor's panels, the pane a tile of the dock holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// The panel's tab title.
    pub fn name(self) -> &'static str {
        match self {
            Self::SceneHierarchy => "Scene Hierarchy",
            Self::Viewport => "Viewport",
            Self::Game => "Game",
            Self::Animator => "Animator",
            Self::Inspector => "Inspector",
            Self::ContentBrowser => "Content Browser",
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

    fn panel_icon(
        &mut self,
        tiles: &Tiles<PanelId>,
        tile_id: TileId,
    ) -> Option<&'static re_ui::Icon> {
        match tiles.get(tile_id)? {
            Tile::Pane(pane) => self.get_mut(*pane).icon(),
            _ => None,
        }
    }
}

pub struct PanelManager<'a> {
    pub panels: &'a mut Panels,
    pub state: &'a mut EditorAppState,
}

impl egui_tiles::Behavior<PanelId> for PanelManager<'_> {
    fn pane_ui(&mut self, ui: &mut Ui, _tile_id: TileId, pane: &mut PanelId) -> UiResponse {
        calyx_engine::profile_scope!("Panel", pane.name());
        self.panels.get_mut(*pane).ui(ui, self.state);
        UiResponse::None
    }

    fn tab_title_for_pane(&mut self, pane: &PanelId) -> WidgetText {
        pane.name().into()
    }

    fn tab_ui(
        &mut self,
        tiles: &mut Tiles<PanelId>,
        ui: &mut Ui,
        id: Id,
        tile_id: TileId,
        tab_state: &TabState,
    ) -> Response {
        let label = self.tab_title_for_tile(tiles, tile_id);
        let icon = self.panels.panel_icon(tiles, tile_id);
        let InnerResponse { response, .. } = TabWidget::new(
            self,
            ui,
            tiles,
            tile_id,
            tab_state,
            TabDesc {
                label,
                icon,
                selected: false,
                hovered: false,
                closeable: false,
            },
            1.0,
        )
        .show(ui, id, tab_state);
        response
    }

    // fn drag_ui(&mut self, tiles: &Tiles<&'static str>, ui: &mut Ui, tile_id: TileId) {
    //     let label = self.tab_title_for_tile(tiles, tile_id);
    //     let icon = self.panel_icon(tiles, tile_id);
    //     let tab_widget = TabWidget::new(
    //         self,
    //         ui,
    //         tiles,
    //         tile_id,
    //         &TabState {
    //             active: true,
    //             is_being_dragged: true,
    //             ..Default::default()
    //         },
    //         TabDesc {
    //             label,
    //             icon,
    //             selected: false,
    //             hovered: true,
    //             closeable: false,
    //         },
    //         0.5,
    //     );
    //
    //     let frame = egui::Frame {
    //         inner_margin: egui::Margin::same(0.),
    //         outer_margin: egui::Margin::same(0.),
    //         rounding: egui::Rounding::ZERO,
    //         shadow: Default::default(),
    //         fill: egui::Color32::TRANSPARENT,
    //         stroke: egui::Stroke::NONE,
    //     };
    //
    //     frame.show(ui, |ui| {
    //         tab_widget.paint(ui);
    //     });
    // }

    /// The height of the bar holding tab titles.
    fn tab_bar_height(&self, _style: &egui::Style) -> f32 {
        re_ui::DesignTokens::title_bar_height()
    }

    // Styling:

    fn dragged_overlay_color(&self, visuals: &egui::Visuals) -> egui::Color32 {
        visuals.panel_fill.gamma_multiply(0.5)
    }

    fn simplification_options(&self) -> SimplificationOptions {
        SimplificationOptions {
            prune_empty_tabs: true,
            prune_single_child_tabs: true,
            prune_empty_containers: true,
            prune_single_child_containers: true,
            all_panes_must_have_tabs: true,
            join_nested_linear_containers: true,
        }
    }

    fn tab_bar_color(&self, visuals: &egui::Visuals) -> egui::Color32 {
        visuals.panel_fill.gamma_multiply(0.5)
    }

    /// When drag-and-dropping a tile, the candidate area is drawn with this stroke.
    fn drag_preview_stroke(&self, _visuals: &egui::Visuals) -> egui::Stroke {
        egui::Stroke::new(1.0_f32, egui::Color32::WHITE.gamma_multiply(0.5))
    }

    /// When drag-and-dropping a tile, the candidate area is drawn with this background color.
    fn drag_preview_color(&self, _visuals: &egui::Visuals) -> egui::Color32 {
        egui::Color32::WHITE.gamma_multiply(0.1)
    }
}
