use calyx_engine::ui::{standalone_ui_context, text, UiInput, UiKey, UiKeyboardEvent, UiRuntime};

use super::*;
use crate::ui::theme::{theme, tool};

const VIEW: UiSize = UiSize::new(1600.0, 900.0);

const SEARCH: &str = "objects/search";
const ADD: &str = "objects/add";

/// A dock on its own, in which the objects have two tools.
#[derive(Default)]
struct Harness {
    runtime: UiRuntime,
    layouts: Layouts,
    mark: Option<Mark>,
}

impl Harness {
    fn frame(&mut self, input: UiInput) -> UiFrame {
        let theme = theme();
        let root = build(&theme, self.layouts.dock(), |panel| {
            let tools = match panel {
                PanelId::SceneHierarchy => vec![
                    tool(&theme, "search").id(SEARCH),
                    tool(&theme, "plus").id(ADD),
                ],
                _ => Vec::new(),
            };
            PanelElements {
                content: text(panel.name()),
                tools,
            }
        });
        let view = UiRect::from_min_size(UiPoint::new(0.0, 0.0), VIEW);
        let ui = standalone_ui_context().with_theme(&theme, VIEW);
        let frame = self.runtime.frame(&root, &ui, view, input, &theme);
        self.mark = update(&frame, &mut self.layouts);
        frame
    }

    fn pointer(&mut self, at: UiPoint, down: bool) -> UiFrame {
        self.frame(UiInput {
            pointer_position: Some(at),
            pointer_down: down,
            delta_time: 0.016,
            ..Default::default()
        })
    }

    fn click(&mut self, id: String) -> UiFrame {
        let at = self.rect(id).center();
        self.pointer(at, false);
        self.pointer(at, true);
        self.pointer(at, false)
    }

    fn rect(&mut self, id: String) -> UiRect {
        let frame = self.frame(UiInput::default());
        rect_of(&frame, id.clone()).unwrap_or_else(|| panic!("no {id}"))
    }

    fn body(&mut self, panel: PanelId) -> UiRect {
        self.rect(panel_id("body", panel))
    }

    /// Presses the tab of `panel` and drags it to `to`.
    fn drag(&mut self, panel: PanelId, to: UiPoint) {
        let from = self.rect(panel_id("tab", panel)).center();
        self.pointer(from, false);
        self.pointer(from, true);
        self.pointer(to, true);
    }

    fn drop(&mut self, panel: PanelId, to: UiPoint) {
        self.drag(panel, to);
        self.pointer(to, false);
    }

    fn dock(&self) -> &Dock {
        self.layouts.dock()
    }
}

/// The point of `rect` at these shares of its width and height.
fn at(rect: UiRect, x: f32, y: f32) -> UiPoint {
    UiPoint::new(
        rect.min.x + x * rect.width(),
        rect.min.y + y * rect.height(),
    )
}

fn group_of(dock: &Dock, panel: PanelId) -> Vec<PanelId> {
    let mut groups = groups(dock).into_iter().map(|(_, panels)| panels);
    groups.find(|panels| panels.contains(&panel)).unwrap()
}

#[test]
fn the_default_layout_has_three_columns_with_the_assets_under_the_scene() {
    let mut editor = Harness::default();
    let objects = editor.body(PanelId::SceneHierarchy);
    let scene = editor.body(PanelId::Viewport);
    let assets = editor.body(PanelId::ContentBrowser);
    let inspector = editor.body(PanelId::Inspector);
    // One pixel is between them, for the line.
    assert_eq!(scene.min.x - objects.max.x, DOCK_LINE);
    assert_eq!(inspector.min.x - scene.max.x, DOCK_LINE);
    assert_eq!((assets.min.x, assets.max.x), (scene.min.x, scene.max.x));
    assert!(assets.min.y > scene.max.y);
    assert_eq!((objects.max.y, assets.max.y), (VIEW.height, VIEW.height));
    assert_eq!((objects.min.x, inspector.max.x), (0.0, VIEW.width));
}

#[test]
fn a_click_on_a_tab_shows_its_panel() {
    let mut editor = Harness::default();
    editor.click(panel_id("tab", PanelId::Terminal));
    let frame = editor.frame(UiInput::default());
    assert!(body_rect(&frame, PanelId::Terminal).is_some());
    assert!(body_rect(&frame, PanelId::ContentBrowser).is_none());
    assert_eq!(editor.layouts.chosen(), Some("Default"));
}

#[test]
fn a_tab_dropped_in_the_middle_of_a_group_joins_it() {
    let mut editor = Harness::default();
    let inspector = editor.body(PanelId::Inspector);
    let middle = at(inspector, 0.5, 0.5);
    editor.drag(PanelId::Terminal, middle);
    assert!(matches!(editor.mark, Some(Mark::Space(rect)) if rect.contains(middle)));
    assert_eq!(*editor.dock(), Dock::default_layout());
    editor.pointer(middle, false);
    assert_eq!(editor.mark, None);
    let group = group_of(editor.dock(), PanelId::Inspector);
    assert_eq!(group, [PanelId::Inspector, PanelId::Terminal]);
}

#[test]
fn a_tab_dropped_at_the_edge_of_a_group_lands_where_the_mark_was() {
    let mut editor = Harness::default();
    let scene = editor.body(PanelId::Viewport);
    editor.drag(PanelId::Terminal, at(scene, 0.8, 0.5));
    let Some(Mark::Space(mark)) = editor.mark else {
        panic!("no mark");
    };
    editor.pointer(at(scene, 0.8, 0.5), false);
    let console = editor.body(PanelId::Terminal);
    assert!(
        (console.min.x - mark.min.x).abs() < 8.0,
        "{console:?} {mark:?}"
    );
    assert!(
        (console.max.x - mark.max.x).abs() < 8.0,
        "{console:?} {mark:?}"
    );
    assert!(
        (console.max.y - mark.max.y).abs() < 8.0,
        "{console:?} {mark:?}"
    );
}

#[test]
fn a_tab_dropped_at_the_edge_of_the_window_gets_all_of_that_side() {
    let whole = UiRect::from_min_size(UiPoint::new(0.0, 0.0), VIEW);
    for (x, y) in [(0.002, 0.5), (0.998, 0.5), (0.5, 0.995), (0.5, 0.003)] {
        let mut editor = Harness::default();
        editor.drop(PanelId::Terminal, at(whole, x, y));
        let console = editor.body(PanelId::Terminal);
        let fills = [
            console.width() == VIEW.width,
            console.height() > VIEW.height - 40.0,
        ];
        assert!(fills.contains(&true), "{x} {y} gives {console:?}");
        assert!(console.contains(at(whole, x, y)) || y < 0.01);
    }
}

#[test]
fn a_tab_dropped_between_two_tabs_goes_there() {
    let mut editor = Harness::default();
    let game = editor.rect(panel_id("tab", PanelId::Game));
    let to = at(game, 0.1, 0.5);
    editor.drag(PanelId::Terminal, to);
    assert!(matches!(editor.mark, Some(Mark::Line(rect)) if rect.max.x <= game.min.x + 4.0));
    editor.pointer(to, false);
    use PanelId::*;
    let group = group_of(editor.dock(), Viewport);
    assert_eq!(group, [Viewport, Terminal, Game, Animator]);

    // In its own group a tab changes only its place.
    let animator = editor.rect(panel_id("tab", Animator));
    editor.drop(Viewport, at(animator, 0.9, 0.5));
    let group = group_of(editor.dock(), Viewport);
    assert_eq!(group, [Terminal, Game, Animator, Viewport]);
}

#[test]
fn escape_and_a_drop_outside_the_dock_change_nothing() {
    let mut editor = Harness::default();
    let before = editor.layouts.clone();
    let inspector = editor.body(PanelId::Inspector);
    editor.drop(PanelId::Terminal, UiPoint::new(800.0, -20.0));
    assert_eq!(editor.layouts, before);

    editor.drag(PanelId::Terminal, inspector.center());
    editor.frame(UiInput {
        pointer_position: Some(inspector.center()),
        pointer_down: true,
        keyboard: vec![UiKeyboardEvent::Key(UiKey::Escape)],
        ..Default::default()
    });
    editor.pointer(inspector.center(), false);
    assert_eq!((&editor.layouts, editor.mark), (&before, None));
}

#[test]
fn a_panel_alone_in_its_group_has_no_mark_there() {
    let mut editor = Harness::default();
    let inspector = editor.body(PanelId::Inspector);
    editor.drag(PanelId::Inspector, at(inspector, 0.5, 0.9));
    assert_eq!(editor.mark, None);
}

#[test]
fn a_line_resizes_the_groups_beside_it() {
    let mut editor = Harness::default();
    let objects = editor.body(PanelId::SceneHierarchy);
    let line = UiPoint::new(objects.max.x + 0.5, 400.0);
    editor.pointer(line, false);
    editor.pointer(line, true);
    let to = UiPoint::new(line.x + 100.0, 400.0);
    editor.pointer(to, true);
    assert!(matches!(editor.mark, Some(Mark::Line(rect)) if rect.height() > 800.0));
    editor.pointer(to, false);
    let wider = editor.body(PanelId::SceneHierarchy);
    assert!(
        (wider.width() - objects.width() - 100.0).abs() < 1.5,
        "{wider:?}"
    );
    assert_eq!(editor.layouts.chosen(), None);
}

#[test]
fn every_tab_but_the_last_closes() {
    let mut editor = Harness::default();
    for panel in &PanelId::ALL[1..] {
        editor.click(panel_id("close", *panel));
    }
    assert_eq!(editor.dock().panels(), [PanelId::SceneHierarchy]);
    let frame = editor.frame(UiInput::default());
    let close = panel_id("close", PanelId::SceneHierarchy);
    assert!(rect_of(&frame, close).is_none());
}

#[test]
fn many_tabs_get_narrower_to_fit_their_group() {
    let mut editor = Harness::default();
    use PanelId::*;
    for panel in [Game, Animator, ContentBrowser, Terminal, Profiler] {
        let group = editor.dock().root.find(SceneHierarchy).unwrap();
        let place = Place::Tab { group, index: 9 };
        editor.layouts.move_panel(panel, &place);
    }
    let group = editor.dock().root.find(SceneHierarchy).unwrap();
    let strip = editor.rect(path_id("strip", &group));
    let last = editor.rect(panel_id("tab", Profiler));
    assert!(last.max.x <= strip.max.x, "{last:?} {strip:?}");

    // The tools of the active panel keep their width.
    editor.layouts.show(SceneHierarchy);
    let (search, add) = (editor.rect(SEARCH.into()), editor.rect(ADD.into()));
    let last = editor.rect(panel_id("tab", Profiler));
    assert_eq!((search.width(), add.width()), (28.0, 28.0));
    assert!(last.max.x <= search.min.x, "{last:?} {search:?}");
    assert!(add.max.x <= strip.max.x, "{add:?} {strip:?}");
}

#[test]
fn the_tools_of_a_panel_show_at_the_right_while_its_tab_is_active() {
    let mut editor = Harness::default();
    let strip = editor.rect(path_id("strip", &vec![0]));
    let add = editor.rect(ADD.into());
    assert!(strip.max.x - add.max.x < 8.0, "{add:?} {strip:?}");
    let before = editor.layouts.clone();
    assert!(editor.click(ADD.into()).clicked(ADD));
    assert_eq!(editor.layouts, before);

    let group = vec![0];
    let inspector = Place::Tab { group, index: 1 };
    editor.layouts.move_panel(PanelId::Inspector, &inspector);
    let frame = editor.frame(UiInput::default());
    assert!(rect_of(&frame, ADD.into()).is_none());
}
