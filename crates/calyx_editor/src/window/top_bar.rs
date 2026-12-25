//! The bar at the top of the window: what is open and its menu, play and stop, and at the
//! right the running tasks, the frame rate, the command search and the settings.

use std::time::{Duration, Instant};

use calyx_engine::ui::{
    row, sized_box, text, AlignItems, Anchor, CornerRadius, EdgeInsets, Element, FocusRequest,
    JustifyContent, ListOption, Menu, MenuItem, OptionList, Theme, UiColor, UiContext, UiCursor,
    UiFrame, UiLength, WidgetLook,
};
use num_traits::FromPrimitive;

use crate::actions::{EditorAction, SettingsPage, COMMANDS};
use crate::dock::menu::LayoutMenu;
use crate::task_id::TaskId;
use crate::ui::theme::{
    arrow, caption, icon, quiet, quiet_look, strong, tool, CONTROL_HEIGHT, DOT, FRAME_RATE_WIDTH,
    LEAF, POPUP_MOTION, ROW_MARGIN, SEARCH_ICON, SEARCH_WIDTH, TOP_BAR,
};
use crate::ui::Screen;
use crate::EditorAppState;

pub(super) const DOCUMENT: &str = "top-bar/document";
const MENU: &str = "top-bar/menu";
pub(super) const CLOSE_PREFAB: &str = "top-bar/close-prefab";
pub(super) const PLAY: &str = "top-bar/play";
pub(super) const STOP: &str = "top-bar/stop";
pub(super) const SEARCH: &str = "top-bar/search";
pub(super) const COMMAND_LIST: &str = "top-bar/commands";
pub(super) const SETTINGS: &str = "top-bar/settings";

/// The commands of the menu under the name of what is open, in groups.
static MENU_GROUPS: [&[EditorAction]; 3] = [
    &[
        EditorAction::NewScene,
        EditorAction::OpenScene,
        EditorAction::Save,
        EditorAction::SaveSceneAs,
    ],
    &[EditorAction::Undo, EditorAction::Redo],
    &[
        EditorAction::UpdatePrefabInstances,
        EditorAction::ClosePrefab,
    ],
];

/// How long the bar says why a shortcut did nothing.
const NOTICE_TIME: Duration = Duration::from_secs(4);

/// The list that is open under the bar.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenList {
    Menu,
    Commands,
}

#[derive(Default)]
pub(super) struct TopBar {
    /// The frame rate to show, or 0 before there is one.
    pub(super) fps: usize,
    pub(super) layout: LayoutMenu,
    open: Option<OpenList>,
    /// Why the last shortcut did nothing, and when it was pressed.
    notice: Option<(&'static str, Instant)>,
}

/// The id of the menu item of `action`.
pub(super) fn item_id(action: &EditorAction) -> String {
    format!("{MENU}/{}", action.label())
}

/// What the tooltip of the button `id` says, which runs `action`: what it does, or
/// why it cannot now.
fn hint(theme: &Theme, id: &str, action: &EditorAction, reason: Option<&str>) -> Element {
    let shortcut = Some(action.shortcut()).filter(|shortcut| !shortcut.is_empty());
    row()
        .id(format!("{id}/hint"))
        .enter(POPUP_MOTION)
        .leave(POPUP_MOTION)
        .gap(theme.spacing.lg)
        .align_items(AlignItems::Center)
        .child(text(reason.unwrap_or(action.label())))
        .children(shortcut.map(|shortcut| caption(theme, shortcut)))
}

/// `look` with the icon in `color` while nothing points at it.
fn tinted(mut look: WidgetLook, color: UiColor) -> WidgetLook {
    look.resting.text = color;
    look
}

fn dot(color: UiColor) -> Element {
    let side = UiLength::Px(DOT);
    sized_box()
        .width(side)
        .height(side)
        .flex_shrink(0.0)
        .radius(CornerRadius::all(0.5 * DOT))
        .background(color)
}

/// What the play button does now.
fn play_or_pause(state: &EditorAppState) -> EditorAction {
    if state.session.game.scenes.is_simulating() {
        EditorAction::Pause
    } else {
        EditorAction::Play
    }
}

/// The name of the task that runs in the background, or how many do.
fn running_tasks(state: &EditorAppState) -> Option<String> {
    let background = state.session.background.read();
    match background.task_count() {
        0 => None,
        1 => {
            let id = background.task_list().keys().next()?;
            Some(TaskId::from_isize(*id)?.message().into())
        }
        count => Some(format!("{count} tasks")),
    }
}

impl TopBar {
    /// Opens the list that searches the commands.
    pub(super) fn search_commands(&mut self) {
        self.open = Some(OpenList::Commands);
    }

    /// Shows for a moment why a shortcut did nothing.
    pub(super) fn notice(&mut self, reason: &'static str) {
        self.notice = Some((reason, Instant::now()));
    }

    /// The name of the scene or the prefab that is open, which opens the menu.
    fn document(&self, theme: &Theme, state: &EditorAppState) -> Element {
        let session = &state.session;
        let prefab = session.prefab_mode.prefab();
        let name = match prefab {
            Some(prefab) => prefab.label().to_owned(),
            None => state.view.active_scene.scene_label(),
        };
        let accent = theme.colors.primary.color;
        let unsaved = session.is_scene_dirty();
        row()
            .id(DOCUMENT)
            .cursor(UiCursor::Hand)
            .height(UiLength::Px(CONTROL_HEIGHT))
            .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
            .gap(theme.spacing.md)
            .align_items(AlignItems::Center)
            .look(quiet_look(theme))
            .radius(CornerRadius::all(theme.corners.sm))
            .child(icon("leaf:large", LEAF, accent))
            .children(prefab.map(|_| text("Prefab").text_color(accent)))
            .child(strong(theme, name))
            .children(unsaved.then(|| dot(theme.colors.muted.on)))
            .child(arrow(theme))
            .children((self.open == Some(OpenList::Menu)).then(|| menu(state)))
    }

    /// What prefab mode adds beside the name.
    fn prefab_mode(&self, theme: &Theme, state: &EditorAppState) -> Vec<Element> {
        let session = &state.session;
        if !session.prefab_mode.is_open() {
            return Vec::new();
        }
        let close = EditorAction::ClosePrefab;
        let close =
            tool(theme, "close")
                .id(CLOSE_PREFAB)
                .tooltip(hint(theme, CLOSE_PREFAB, &close, None));
        let roots = session.game.scenes.current_scene().root_objects().count();
        let warning = (roots != 1).then(|| {
            text(format!("A prefab needs one root object, not {roots}"))
                .text_color(theme.buttons.destructive.resting.text)
        });
        std::iter::once(close).chain(warning).collect()
    }

    fn simulation(&self, theme: &Theme, state: &EditorAppState) -> Element {
        let button = |id: &str, name: &str, action: EditorAction, color| {
            let reason = action.unavailable_reason(state);
            tool(theme, name)
                .look(tinted(quiet_look(theme), color))
                .id(id)
                .disabled(reason.is_some())
                .tooltip(hint(theme, id, &action, reason))
        };
        let play = play_or_pause(state);
        let icon = match play {
            EditorAction::Pause => "pause",
            _ => "play",
        };
        row().gap(theme.spacing.md).children([
            button(PLAY, icon, play, theme.colors.primary.color),
            button(STOP, "stop", EditorAction::Stop, theme.colors.surface.on),
        ])
    }

    fn tools(&self, ui: &UiContext, theme: &Theme, state: &EditorAppState) -> Element {
        let search = EditorAction::SearchCommands;
        let search = row()
            .id(SEARCH)
            .cursor(UiCursor::Hand)
            .width(UiLength::Px(SEARCH_WIDTH))
            .height(UiLength::Px(CONTROL_HEIGHT))
            .padding(EdgeInsets::symmetric(ROW_MARGIN, 0.0))
            .gap(theme.spacing.md)
            .align_items(AlignItems::Center)
            .look(theme.text_field)
            .radius(CornerRadius::all(theme.corners.sm))
            .children([
                icon("search", SEARCH_ICON, theme.colors.muted.on),
                quiet(theme, search.label()).width(UiLength::Fill),
                caption(theme, search.shortcut()),
            ])
            .children((self.open == Some(OpenList::Commands)).then(|| commands(ui, state)));
        let settings = EditorAction::OpenSettings(SettingsPage::Project);
        let settings = tool(theme, "settings")
            .id(SETTINGS)
            .tooltip(hint(theme, SETTINGS, &settings, None));
        let fps = (self.fps > 0).then(|| {
            quiet(theme, format!("{} fps", self.fps))
                .width(UiLength::Px(FRAME_RATE_WIDTH))
                .text_anchor(Anchor::CenterRight)
        });
        row()
            .gap(theme.spacing.md)
            .align_items(AlignItems::Center)
            .children(self.status(theme, state))
            .children(fps)
            .child(self.layout.build(ui, theme, state))
            .children([search, settings])
    }

    /// Why a shortcut did nothing, or else the running tasks.
    fn status(&self, theme: &Theme, state: &EditorAppState) -> Option<Element> {
        let notice = self.notice.filter(|(_, at)| at.elapsed() < NOTICE_TIME);
        let (color, message) = match notice {
            Some((reason, _)) => (theme.buttons.destructive.resting.text, reason.to_owned()),
            None => (theme.colors.primary.color, running_tasks(state)?),
        };
        let line = row()
            .gap(theme.spacing.md)
            .align_items(AlignItems::Center)
            .children([dot(color), quiet(theme, message)]);
        Some(line)
    }
}

fn menu(state: &EditorAppState) -> Element {
    let item = |action: &EditorAction| {
        let item = MenuItem::new(item_id(action), action.label()).shortcut(action.shortcut());
        match action.unavailable_reason(state) {
            Some(reason) => item.disabled(reason),
            None => item,
        }
    };
    let mut items = Vec::new();
    for group in MENU_GROUPS {
        if !items.is_empty() {
            items.push(MenuItem::separator());
        }
        items.extend(group.iter().map(item));
    }
    Menu::new(MENU)
        .items(items)
        .build()
        .enter(POPUP_MOTION)
        .leave(POPUP_MOTION)
}

/// The list of every command. The label of a command is the id of its option, as no two
/// have the same.
fn commands(ui: &UiContext, state: &EditorAppState) -> Element {
    let options = COMMANDS.iter().map(|action| {
        let option = ListOption::new(action.label(), action.label())
            .group(action.group())
            .hint(action.shortcut());
        match action.unavailable_reason(state) {
            Some(reason) => option.disabled(reason),
            None => option,
        }
    });
    OptionList::new(COMMAND_LIST)
        .options(options)
        .row_height(CONTROL_HEIGHT)
        .build(ui)
        .enter(POPUP_MOTION)
        .leave(POPUP_MOTION)
}

impl Screen for TopBar {
    fn build(&self, ui: &UiContext, theme: &Theme, state: &EditorAppState) -> Element {
        // The sides are as wide as each other, so that the middle is in the middle.
        let side = |place| {
            row()
                .width(UiLength::Fill)
                .flex_basis(UiLength::Px(0.0))
                .gap(theme.spacing.sm)
                .align_items(AlignItems::Center)
                .justify_content(place)
        };
        let document = side(JustifyContent::Start)
            .child(self.document(theme, state))
            .children(self.prefab_mode(theme, state));
        let tools = side(JustifyContent::End).child(self.tools(ui, theme, state));
        row()
            .width(UiLength::Fill)
            .height(UiLength::Px(TOP_BAR))
            .flex_shrink(0.0)
            .padding(EdgeInsets {
                left: theme.spacing.sm,
                right: ROW_MARGIN,
                ..EdgeInsets::ZERO
            })
            .align_items(AlignItems::Center)
            .background(theme.colors.surface.color)
            .children([document, self.simulation(theme, state), tools])
    }

    fn update(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        self.layout.update(frame, state);
        for (id, list) in [(DOCUMENT, OpenList::Menu), (SEARCH, OpenList::Commands)] {
            if frame.clicked(id) {
                self.open = Some(list);
            }
        }
        for (id, action) in [
            (CLOSE_PREFAB, EditorAction::ClosePrefab),
            (PLAY, play_or_pause(state)),
            (STOP, EditorAction::Stop),
            (SETTINGS, EditorAction::OpenSettings(SettingsPage::Project)),
        ] {
            if frame.clicked(id) {
                state.request(action);
            }
        }
        let in_menu = MENU_GROUPS.iter().copied().flatten();
        let clicked = in_menu.filter(|action| frame.clicked(item_id(action)));
        let picked = frame.picked(COMMAND_LIST);
        let picked = COMMANDS
            .iter()
            .filter(|action| Some(action.label()) == picked);
        for action in clicked.chain(picked) {
            state.request(action.clone());
        }
        if frame.close_requested(MENU) || frame.close_requested(COMMAND_LIST) {
            self.open = None;
        }
    }

    fn take_focus_request(&mut self) -> Option<FocusRequest> {
        self.layout.take_focus_request()
    }
}
