//! The editor's theme and the small elements its screens share. A screen takes
//! every color, font size, distance and corner from the [`Theme`] made here, and
//! never sets its own.
//!
//! - **Layers are close in brightness.** The canvas is darkest, panels are a step
//!   lighter and controls another. Hairlines divide panels, and nothing else has a
//!   border but what floats over the page.
//! - **One accent.** Soft green marks focus, what is chosen and the main action.
//! - **Two weights.** Text is Regular at 13, and 12 for what is secondary.
//!   Headings are Medium.
//! - **One height.** Every row and control is [`CONTROL_HEIGHT`] high. Only the pages and
//!   the answers of the settings are a little higher, [`ANSWER_HEIGHT`].

use calyx_engine::ui::{
    button, checkbox, container, fitted_text, icon_button, image, row, sized_box, text, AlignItems,
    Border, Borders, ColorRole, ColorRoles, CornerRadius, Corners, Easing, EdgeInsets, Element,
    ListOption, Motion, OptionList, PointerEventKind, Spacing, StateLook, TextField, TextStyle,
    Theme, Transition, UiColor, UiContext, UiCursor, UiFont, UiFrame, UiLength, UiPoint, UiSize,
    WidgetLook,
};

use super::icons::LARGE;

/// Behind the panels.
pub const CANVAS: UiColor = UiColor::rgba(23, 25, 24, 255);
const PANEL: UiColor = UiColor::rgba(30, 32, 31, 255);
const RAISED: UiColor = UiColor::rgba(39, 42, 40, 255);
const RAISED_HOVER: UiColor = UiColor::rgba(45, 48, 46, 255);
const RAISED_PRESSED: UiColor = UiColor::rgba(58, 62, 59, 255);
/// Divides panels and the parts of one.
const HAIRLINE: UiColor = UiColor::rgba(45, 48, 46, 255);
/// The edge of what floats over the page, and of a box the player switches.
const EDGE: UiColor = UiColor::rgba(69, 74, 70, 255);
/// Laid over the page under a dialog.
const DIM: UiColor = UiColor::rgba(12, 13, 12, 173);

const TEXT: UiColor = UiColor::rgba(232, 234, 231, 255);
const QUIET: UiColor = UiColor::rgba(163, 169, 164, 255);
/// The folders around the open one in a path, darker than other quiet text.
const CRUMB: UiColor = UiColor::rgba(136, 142, 137, 255);
const FAINT: UiColor = UiColor::rgba(104, 110, 105, 255);

const ACCENT: UiColor = UiColor::rgba(147, 207, 142, 255);
const ACCENT_HOVER: UiColor = UiColor::rgba(169, 238, 163, 255);
const ACCENT_PRESSED: UiColor = UiColor::rgba(118, 176, 113, 255);
/// The fill of what is chosen.
const CHOSEN: UiColor = UiColor::rgba(44, 59, 44, 255);
const ON_ACCENT: UiColor = UiColor::rgba(18, 32, 15, 255);

const RED: UiColor = UiColor::rgba(176, 69, 53, 255);
const RED_PRESSED: UiColor = UiColor::rgba(140, 55, 42, 255);
const RED_TEXT: UiColor = UiColor::rgba(236, 138, 120, 255);
const ON_RED: UiColor = UiColor::rgba(255, 243, 241, 255);
/// What went wrong, in a text.
pub const ERROR: UiColor = RED_TEXT;
/// What the user should look at.
pub const WARNING: UiColor = UiColor::rgba(226, 178, 92, 255);

/// The letters X, Y, Z and W in the fields of a vector.
const AXES: [UiColor; 4] = [
    UiColor::rgba(238, 118, 104, 255),
    UiColor::rgba(134, 205, 112, 255),
    UiColor::rgba(112, 168, 240, 255),
    QUIET,
];

/// How high a row, a button and a field are.
pub const CONTROL_HEIGHT: f32 = 28.0;
/// How high a line of a log or of a table of numbers is.
pub const LINE_HEIGHT: f32 = 22.0;
/// Between the rows of a list, so that their fills do not touch.
pub const ROW_GAP: f32 = 2.0;
/// How high the bar at the top of the window is.
pub const TOP_BAR: f32 = 44.0;
/// How high the strip of tabs at the top of a panel is.
pub const TAB_STRIP: f32 = 34.0;
/// How far the content of a panel is from its sides.
pub const PANEL_MARGIN: f32 = 14.0;
/// How far text is from the sides of the row or the wide button that holds it.
pub const ROW_MARGIN: f32 = 10.0;
/// How far a note is from the control above it.
pub const NOTE_GAP: f32 = 5.0;

/// The room in the bar at the top for the command search and for the frame rate.
pub const SEARCH_WIDTH: f32 = 230.0;
pub const FRAME_RATE_WIDTH: f32 = 56.0;
/// The side of the leaf in the bar at the top.
pub const LEAF: f32 = 18.0;
/// The side of the icon in a field that searches.
pub const SEARCH_ICON: f32 = 14.0;
/// The side of the dot that marks unsaved changes and of the one before a running task.
pub const DOT: f32 = 6.0;

/// The thickness of the line between two groups of panels, of the part of it that takes
/// the pointer, and of the line while the pointer is on it.
pub const DOCK_LINE: f32 = 1.0;
pub const DOCK_GRIP: f32 = 7.0;
pub const DOCK_LIT_LINE: f32 = 3.0;
/// How near the edge of the dock a tab is dropped to split all of it, and the same at the
/// top, where the tabs are near the edge.
pub const DOCK_EDGE: f32 = 12.0;
pub const DOCK_TOP_EDGE: f32 = 6.0;
/// The mark between two tabs: its width, and how much shorter than the strip it is.
pub const TAB_MARK: f32 = 3.0;
pub const TAB_MARK_INSET: f32 = 5.0;
/// How far the mark of a panel's new place is inside it.
pub const PLACE_INSET: f32 = 4.0;
/// How strong that mark's fill is and the shade under it, which let the panel show.
pub const PLACE_FILL: f32 = 0.25;
pub const PLACE_SHADE: f32 = 0.5;
/// The least length of a panel in either direction, and the least widths of those that
/// need more.
pub const LEAST_PANEL: f32 = 140.0;
pub const LEAST_OBJECTS: f32 = 180.0;
pub const LEAST_INSPECTOR: f32 = 276.0;
/// How wide the list of the layouts is.
pub const LAYOUTS_WIDTH: f32 = 240.0;
/// The side of an icon in a row of a list.
pub const ROW_ICON: f32 = 14.0;
/// The side of a button in a row of a list, and how far its icon is from its edge.
pub const ROW_BUTTON: f32 = 20.0;
pub const ROW_BUTTON_MARGIN: f32 = 3.0;

/// How far the content of a dialog is from its edge.
pub const DIALOG_MARGIN: f32 = 20.0;
/// How wide a question of the editor is.
pub const PROMPT_WIDTH: f32 = 380.0;
/// The size of the settings where the window has the room.
pub const SETTINGS_SIZE: UiSize = UiSize::new(820.0, 560.0);
/// The list of the settings' pages, and between two of them.
pub const PAGES_WIDTH: f32 = 184.0;
pub const PAGES_GAP: f32 = 3.0;
/// How far the content of a page is from its sides.
pub const PAGE_MARGIN: f32 = 24.0;
/// How high the pages and the answers of the settings are.
pub const ANSWER_HEIGHT: f32 = 32.0;
/// How far the label of an answer is from its sides.
pub const ANSWER_MARGIN: f32 = 14.0;
/// The column with the names of the settings.
pub const SETTING_NAME_WIDTH: f32 = 150.0;
/// The percentage after a slider.
pub const PERCENT_WIDTH: f32 = 44.0;
/// How high a box with long output gets before it scrolls.
pub const OUTPUT_HEIGHT: f32 = 130.0;

/// How far a row of a tree starts after the one it is in.
pub const TREE_INDENT: f32 = 14.0;
/// The side of the arrow before a row that opens, and of the one between two folders of a
/// path.
pub const ROW_ARROW: f32 = 12.0;

/// How wide and high a thumbnail is until the user changes it.
pub const THUMBNAIL: f32 = 72.0;
/// The largest icon in place of a thumbnail.
pub const LARGEST_ICON: f32 = 40.0;
/// The room for the name and the kind of a file under its thumbnail.
pub const TILE_TEXT: f32 = 40.0;
/// The files with at least this width have the search beside the path and not under it.
pub const WIDE_ASSETS: f32 = 440.0;
/// The search beside the path.
pub const ASSET_SEARCH_WIDTH: f32 = 180.0;
/// The slider for the size of the thumbnails.
pub const SIZE_SLIDER_WIDTH: f32 = 90.0;
/// The least width of the folders and of the files beside them.
pub const LEAST_FOLDERS: f32 = 90.0;
pub const LEAST_FILES: f32 = 140.0;

/// A field that holds one word or a number.
pub const SHORT_FIELD_WIDTH: f32 = 110.0;
/// The columns of the log with the time and the level.
pub const LOG_TIME_WIDTH: f32 = 54.0;
pub const LOG_LEVEL_WIDTH: f32 = 48.0;
/// The most room the whole text of a line of the log takes.
pub const WHOLE_LINE_HEIGHT: f32 = 120.0;

/// A profiler with at least this width has the scopes beside the summary and not under it.
pub const WIDE_PROFILER: f32 = 760.0;
/// How wide the summary beside the scopes is.
pub const SUMMARY_WIDTH: f32 = 380.0;

/// The field of view in the toolbar of the scene view, with an icon before it.
pub const FIELD_OF_VIEW_WIDTH: f32 = 62.0;
/// The mark at the left of a row that the user drags the row by.
pub const GRIP: f32 = 12.0;
/// The least width of the column with the parameters of an animator.
pub const LEAST_PARAMETERS: f32 = 220.0;

/// The box of a checkbox has sharper corners than other controls.
const CHECK_CORNER: f32 = 2.5;

/// The sizes in a graph of states, in points at full size.
pub mod graph {
    /// The least width of the graph in its panel.
    pub const MIN_WIDTH: f32 = 160.0;
    /// How high a state is, and how wide at least.
    pub const STATE_HEIGHT: f32 = 36.0;
    pub const STATE_WIDTH: f32 = 120.0;
    /// Between the transitions that join the same two states.
    pub const TRANSITION_GAP: f32 = 16.0;
    /// How far beside a transition the pointer is still on it.
    pub const TRANSITION_REACH: f32 = TRANSITION_GAP / 2.0;
    pub const LINE_WIDTH: f32 = 1.5;
    /// A line that is selected or under the pointer.
    pub const LIT_LINE_WIDTH: f32 = 3.0;
    pub const ARROW: f32 = 8.0;
    pub const LIT_ARROW: f32 = 14.0;
    /// The room around the states when the view shows all of them.
    pub const FIT_MARGIN: f32 = 40.0;
    /// How far the pointer moves with a button down before that is a drag and no click.
    pub const DRAG_THRESHOLD: f32 = 4.0;
}

/// How fast a widget goes from one state to another.
const STATE_CHANGE: Transition = Transition::new(0.1, Easing::EaseOut);

/// How a dialog comes and goes.
pub const DIALOG_MOTION: Motion = Motion::new(Transition::new(0.16, Easing::EaseOut))
    .opacity(0.0)
    .scale(0.96);
/// How small things that float come and go, such as a list or a tooltip.
pub const POPUP_MOTION: Motion = Motion::new(Transition::new(0.12, Easing::EaseOut))
    .opacity(0.0)
    .offset(UiPoint::new(0.0, 4.0));

/// How thick the thinnest line is.
pub const THIN_LINE: f32 = 1.0;

/// How wide the inspector is taken to be before its first frame.
pub const INSPECTOR_WIDTH: f32 = 320.0;
/// The part of the inspector's width that the names of the fields get, within limits.
pub const NAME_SHARE: f32 = 0.38;
pub const LEAST_NAME_COLUMN: f32 = 85.0;
pub const MOST_NAME_COLUMN: f32 = 150.0;
/// The least room for the name of a field, however far it is indented.
pub const SHORTEST_NAME: f32 = 48.0;
/// How far the fields inside another one are from its name.
pub const FIELD_INDENT: f32 = 14.0;
/// The icon beside the name of what the inspector shows.
pub const HEAD_ICON: f32 = 16.0;
/// The arrow that opens and closes a section, and the pin in its head.
pub const FOLD_ARROW: f32 = 12.0;
/// Between the parts of the head of a section.
pub const SECTION_GAP: f32 = 7.0;
/// The icon and the thumbnail at the start of a field.
pub const FIELD_ICON: f32 = 14.0;
pub const FIELD_THUMBNAIL: f32 = 18.0;
pub const FIELD_THUMBNAIL_CORNER: f32 = 3.0;
/// The least width of a part of a vector, for its letter and a number.
pub const VECTOR_PART: f32 = 44.0;
/// A control that says what kind of value the one beside it takes.
pub const KIND_WIDTH: f32 = 96.0;
/// The least room for the device of a binding and its key or button. With less, they go
/// below the name, as do the parts of the next two.
pub const BINDING_WIDTH: f32 = 210.0;
/// The least room for the parameter of a condition, what it is compared with and how.
pub const CONDITION_WIDTH: f32 = 250.0;
/// The least room for the source of a texture and the texture.
pub const TEXTURE_WIDTH: f32 = 210.0;
/// The button that removes an element of a list.
pub const REMOVE_WIDTH: f32 = 22.0;
/// How thick the mark is that shows where a dragged element goes.
pub const DROP_MARK: f32 = 2.0;

/// The graph of a curve, its line, and the radius of a key on it.
pub const CURVE_HEIGHT: f32 = 72.0;
pub const CURVE_LINE: f32 = 1.5;
pub const CURVE_KEY: f32 = 4.0;
/// How far from the middle of a key the pointer still takes hold of it.
pub const CURVE_KEY_REACH: f32 = 7.0;
/// The menu with the fields of a key.
pub const KEY_MENU_WIDTH: f32 = 200.0;

/// The strip of a gradient, and the marker of a key below it.
pub const GRADIENT_HEIGHT: f32 = 20.0;
pub const MARKER: UiSize = UiSize::new(10.0, 13.0);
/// How high the tip of a marker is, which points at the time of its key.
pub const MARKER_TIP: f32 = 4.0;
pub const MARKER_CORNER: f32 = 1.0;
/// The board behind the colors of a gradient, which shows through where they are not
/// opaque, and the side of a square of it.
pub const CHECKERS: [UiColor; 2] = [
    UiColor::rgba(204, 204, 204, 255),
    UiColor::rgba(140, 140, 140, 255),
];
pub const CHECKER_SIDE: f32 = 5.0;

/// The editor's theme.
pub fn theme() -> Theme {
    let colors = ColorRoles {
        surface: ColorRole::new(PANEL, TEXT),
        muted: ColorRole::new(RAISED, QUIET),
        field: ColorRole::new(RAISED, TEXT),
        primary: ColorRole::new(ACCENT, ON_ACCENT),
        secondary: ColorRole::new(RAISED, TEXT),
        destructive: ColorRole::new(RED, ON_RED),
        border: HAIRLINE,
        ring: ACCENT,
    };
    let mut theme = Theme::new(colors);
    theme.text.display = TextStyle::new(UiFont::Medium, 18.0, TEXT);
    theme.text.title = TextStyle::new(UiFont::Medium, 15.0, TEXT);
    theme.text.body = TextStyle::new(UiFont::Regular, 13.0, TEXT);
    theme.text.label = TextStyle::new(UiFont::Regular, 13.0, TEXT);
    theme.text.caption = TextStyle::new(UiFont::Regular, 12.0, QUIET);
    theme.spacing = Spacing {
        xs: 4.0,
        sm: 6.0,
        md: 8.0,
        lg: 12.0,
        xl: 16.0,
    };
    // The ring of focus has the thick one, in whole pixels.
    theme.borders = Borders {
        thin: THIN_LINE,
        thick: 1.5,
    };
    theme.corners = Corners {
        sm: 6.0,
        md: 8.0,
        lg: 12.0,
    };

    let plain = |background, text| StateLook::new(background, text, UiColor::TRANSPARENT);
    let look = |resting, hovered, pressed| WidgetLook {
        resting,
        hovered,
        pressed,
        focused: resting,
        selected: resting,
        disabled: plain(RAISED.with_alpha(0.5), FAINT),
        transition: Transition::NONE,
    };
    theme.buttons.primary = look(
        plain(ACCENT, ON_ACCENT),
        plain(ACCENT_HOVER, ON_ACCENT),
        plain(ACCENT_PRESSED, ON_ACCENT),
    );
    theme.buttons.secondary = look(
        plain(RAISED, TEXT),
        plain(RAISED_HOVER, TEXT),
        plain(RAISED_PRESSED, TEXT),
    );
    theme.buttons.destructive = look(
        plain(RAISED, RED_TEXT),
        plain(RED, ON_RED),
        plain(RED_PRESSED, ON_RED),
    );
    theme.list_row = WidgetLook {
        // A menu item shows focus with its fill only.
        focused: plain(RAISED, TEXT),
        selected: plain(CHOSEN, TEXT),
        disabled: plain(UiColor::TRANSPARENT, FAINT),
        ..look(
            plain(UiColor::TRANSPARENT, TEXT),
            plain(RAISED, TEXT),
            plain(RAISED_PRESSED, TEXT),
        )
    };
    // The mark goes with the pointer and the arrows, so no other fill shows focus.
    theme.option = row_look(&theme);
    theme.option_gap = ROW_GAP;
    theme.axes = AXES;
    theme.buttons.choice = WidgetLook {
        resting: plain(UiColor::TRANSPARENT, QUIET),
        focused: plain(UiColor::TRANSPARENT, QUIET),
        ..theme.list_row
    };
    theme.text_field = theme.buttons.secondary;
    let toggle = |background, border| StateLook::new(background, TEXT, border);
    theme.toggle = WidgetLook {
        resting: toggle(RAISED, EDGE),
        hovered: toggle(RAISED_HOVER, QUIET),
        pressed: toggle(RAISED_PRESSED, TEXT),
        focused: toggle(RAISED, EDGE),
        selected: toggle(CHOSEN, ACCENT),
        disabled: StateLook::new(PANEL, FAINT, RAISED_PRESSED),
        transition: Transition::NONE,
    };
    let slider = |fill| plain(RAISED_PRESSED, fill);
    theme.slider = WidgetLook {
        disabled: plain(RAISED, FAINT),
        ..look(slider(ACCENT), slider(ACCENT_HOVER), slider(ACCENT_PRESSED))
    };
    theme.tooltip.background = PANEL;
    theme.tooltip.border = EDGE;
    theme.popover.border = EDGE;
    theme.dialog.border = RAISED_PRESSED;
    theme.dialog_dim = DIM;
    theme.scroll_bar.color = EDGE;
    theme.scroll_bar.width = 6.0;
    theme.selection = ACCENT.with_alpha(0.32);
    theme.eased(STATE_CHANGE)
}

/// `color` for what egui paints.
pub fn egui_color(color: UiColor) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a)
}

/// The look of a row in a list. The ring alone marks its focus, so that it is not
/// taken for the row under the pointer.
pub fn row_look(theme: &Theme) -> WidgetLook {
    WidgetLook {
        focused: theme.list_row.resting,
        ..theme.list_row
    }
}

/// The look of a button that shows no box until the pointer is on it.
pub fn quiet_look(theme: &Theme) -> WidgetLook {
    WidgetLook {
        selected: theme.buttons.choice.resting,
        ..theme.buttons.choice
    }
}

/// `look`, or its disabled state while the button `is_off`. The button keeps focus
/// then. One that turns itself off with `disabled` would lose it.
pub fn look_while(look: WidgetLook, is_off: bool) -> WidgetLook {
    if !is_off {
        return look;
    }
    WidgetLook {
        resting: look.disabled,
        hovered: look.disabled,
        pressed: look.disabled,
        focused: look.disabled,
        ..look
    }
}

/// The edge of what floats over the page.
pub fn floating_edge(theme: &Theme) -> Border {
    Border::solid(theme.tooltip.border, theme.borders.thin)
}

pub fn title(theme: &Theme, value: impl Into<String>) -> Element {
    text(value).text_style(theme.text.title)
}

/// The name of a section, or another text that stands out.
pub fn strong(theme: &Theme, value: impl Into<String>) -> Element {
    text(value)
        .text_style(theme.text.body)
        .font(theme.text.title.font)
}

pub fn quiet(theme: &Theme, value: impl Into<String>) -> Element {
    text(value).text_color(theme.colors.muted.on)
}

pub fn caption(theme: &Theme, value: impl Into<String>) -> Element {
    text(value).text_style(theme.text.caption)
}

/// The icon `name`, `side` units wide and high.
pub fn icon(name: &str, side: f32, color: UiColor) -> Element {
    let name = if side > 20.0 {
        format!("{name}{LARGE}")
    } else {
        name.to_owned()
    };
    let side = UiLength::Px(side);
    image(name).width(side).height(side).text_color(color)
}

/// Tells that a button opens a list.
pub fn arrow(theme: &Theme) -> Element {
    icon("down", 12.0, theme.colors.muted.on).flex_shrink(0.0)
}

/// A button with a label, as high as every control.
pub fn action(theme: &Theme, name: &str) -> Element {
    button(name)
        .height(UiLength::Px(CONTROL_HEIGHT))
        .padding(EdgeInsets::symmetric(theme.spacing.lg, 0.0))
}

/// A field or a combobox as high as every control, in the look of a text field and as
/// wide as there is room.
pub fn field(theme: &Theme, field: Element) -> Element {
    field
        .look(theme.text_field)
        // Without a border of its own it has the ring of any widget.
        .border(Border::none())
        .radius(CornerRadius::all(theme.corners.sm))
        .width(UiLength::Fill)
        .height(UiLength::Px(CONTROL_HEIGHT))
        .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
}

/// A square button with an icon and no box.
pub fn tool(theme: &Theme, icon: &str) -> Element {
    let side = UiLength::Px(CONTROL_HEIGHT);
    icon_button(icon)
        .look(quiet_look(theme))
        .width(side)
        .height(side)
        .padding(EdgeInsets::all(theme.spacing.sm))
}

/// A field that searches a panel for what the user types. While it holds text it has a
/// button that empties it. [`searched`] reads both.
pub fn search_field(theme: &Theme, id: &str, query: &str, placeholder: &str) -> Element {
    let lens = icon("search", SEARCH_ICON, theme.colors.muted.on).flex_shrink(0.0);
    let mut search = TextField::new(id, query)
        .placeholder(placeholder)
        .leading(lens);
    if !query.is_empty() {
        let side = UiLength::Px(18.0);
        let clear = icon_button("close")
            .id(format!("{id}/clear"))
            .look(quiet_look(theme))
            .width(side)
            .height(side)
            .padding(EdgeInsets::all(theme.spacing.xs))
            .radius(CornerRadius::all(theme.spacing.xs));
        search = search.trailing(clear);
    }
    field(theme, search.build())
}

/// What the user changed the [`search_field`] `id` to in this frame, unless it is still
/// `query`.
pub fn searched(frame: &UiFrame, id: &str, query: &str) -> Option<String> {
    if frame.clicked(format!("{id}/clear")) {
        return Some(String::new());
    }
    let text = frame.text(id).filter(|text| *text != query);
    text.map(str::to_owned)
}

/// A [`tool`] that is on or off.
pub fn toggle_tool(theme: &Theme, icon: &str, is_on: bool) -> Element {
    tool(theme, icon).look(theme.buttons.choice).selected(is_on)
}

/// A button without a box that names what is chosen for `name` and opens a list, which is
/// a child of it.
pub fn picker(theme: &Theme, name: &str, chosen: &str) -> Element {
    row()
        .cursor(UiCursor::Hand)
        .flex_shrink(0.0)
        .height(UiLength::Px(CONTROL_HEIGHT))
        .padding(EdgeInsets::symmetric(theme.spacing.md, 0.0))
        .gap(theme.spacing.md)
        .align_items(AlignItems::Center)
        .look(quiet_look(theme))
        .radius(CornerRadius::all(theme.corners.sm))
        .children([quiet(theme, name), text(chosen), arrow(theme)])
}

/// The list of a combobox or a [`picker`] that lets the user choose one of `names`.
pub fn name_list<T: Into<String>>(
    ui: &UiContext,
    id: &str,
    names: impl IntoIterator<Item = T>,
    chosen: &str,
) -> Element {
    let options = names.into_iter().map(|name| {
        let name = name.into();
        ListOption::new(name.clone(), name)
    });
    OptionList::new(id)
        .options(options)
        .chosen([chosen])
        .row_height(CONTROL_HEIGHT)
        .build(ui)
        .enter(POPUP_MOTION)
        .leave(POPUP_MOTION)
}

/// The line of controls at the top of a panel.
pub fn toolbar(theme: &Theme) -> Element {
    row()
        .width(UiLength::Fill)
        .flex_shrink(0.0)
        .padding(EdgeInsets::all(theme.spacing.xs))
        .gap(theme.spacing.xs)
        .align_items(AlignItems::Center)
        .clip(true)
}

/// One of a few options side by side.
pub fn choice(theme: &Theme, id: &str, name: &str, is_chosen: bool) -> Element {
    button(name)
        .id(id)
        .look(theme.buttons.choice)
        .selected(is_chosen)
        .height(UiLength::Px(CONTROL_HEIGHT))
        .padding(EdgeInsets::symmetric(ROW_MARGIN, 0.0))
}

/// A line across the parent.
pub fn hairline(theme: &Theme) -> Element {
    sized_box()
        .width(UiLength::Fill)
        .height(UiLength::Px(theme.borders.thin))
        .flex_shrink(0.0)
        .background(theme.colors.border)
}

/// A control beside its name, which is `name_width` wide.
pub fn property(theme: &Theme, name: &str, name_width: f32, control: Element) -> Element {
    row().width(UiLength::Fill).gap(theme.spacing.md).children([
        quiet(theme, name)
            .width(UiLength::Px(name_width))
            .height(UiLength::Px(CONTROL_HEIGHT))
            .flex_shrink(0.0)
            .text_anchor(calyx_engine::ui::Anchor::CenterLeft),
        control.width(UiLength::Fill),
    ])
}

/// Room around the box and the label of a checkbox or a radio button, so that
/// the ring of focus is as far from one as from the other. It takes no space.
pub fn option_room(theme: &Theme, option: Element) -> Element {
    let room = EdgeInsets::symmetric(theme.spacing.xs, theme.borders.thin);
    option.padding(room).margin(EdgeInsets {
        left: -room.left,
        top: -room.top,
        right: -room.right,
        bottom: -room.bottom,
    })
}

pub fn check_box(label: &str, is_on: bool) -> Element {
    checkbox(label, is_on).radius(CornerRadius::all(CHECK_CORNER))
}

/// The look of a row in a list that selects several, the one the options of a combobox
/// have. What is chosen has another fill than what the pointer is on, and a stronger one
/// when it is both.
pub fn option_look(theme: &Theme, is_chosen: bool, is_marked: bool) -> WidgetLook {
    let row = row_look(theme);
    let mut state = match (is_chosen, is_marked) {
        (true, _) => row.selected,
        (false, true) => row.hovered,
        (false, false) => row.resting,
    };
    if is_chosen && is_marked {
        let accent = theme.colors.primary.color;
        state.background = state.background.lerp(accent, 0.16);
    }
    WidgetLook {
        resting: state,
        hovered: state,
        focused: state,
        ..row
    }
}

/// The look of a folder in a path: no fill, and white text under the pointer.
pub fn crumb_look(theme: &Theme) -> WidgetLook {
    let state = |text| StateLook::new(UiColor::TRANSPARENT, text, UiColor::TRANSPARENT);
    let resting = state(CRUMB);
    WidgetLook {
        resting,
        hovered: state(UiColor::WHITE),
        pressed: state(UiColor::WHITE),
        focused: resting,
        ..quiet_look(theme)
    }
}

/// The strip at the top of a panel, for its tabs.
pub fn tab_strip(theme: &Theme) -> Element {
    row()
        .width(UiLength::Fill)
        .height(UiLength::Px(TAB_STRIP))
        .flex_shrink(0.0)
        .padding(EdgeInsets {
            bottom: 0.0,
            ..EdgeInsets::all(theme.spacing.sm)
        })
        .background(CANVAS)
}

/// The tab `name` of a panel. The active one has the color of the panel. A button
/// before the name closes it when `close` has the id of one. The button always
/// shows, so that a tab is as wide with the pointer over it as without.
pub fn tab(theme: &Theme, name: &str, is_active: bool, close: Option<String>) -> Element {
    let corner = theme.corners.sm;
    let mut look = quiet_look(theme);
    look.selected = theme.buttons.secondary.resting;
    // As the strip under it, so that the picture of a dragged tab can be read anywhere.
    look.resting.background = CANVAS;
    look.selected.background = theme.colors.surface.color;
    let side = theme.spacing.lg;
    // The cross itself is as far from the left side as the name is from the right.
    let around = 4.0;
    let left = if close.is_some() { side - around } else { side };
    let close = close.map(|id| {
        icon_button("close")
            .id(id)
            .look(quiet_look(theme))
            .width(UiLength::Px(18.0))
            .height(UiLength::Px(18.0))
            .padding(EdgeInsets::all(around))
            .margin(EdgeInsets {
                right: around,
                ..EdgeInsets::ZERO
            })
            .radius(CornerRadius::all(around))
            .stop_going_up(PointerEventKind::Click)
    });
    row()
        .look(look)
        .selected(is_active)
        .height(UiLength::Px(CONTROL_HEIGHT))
        .padding(EdgeInsets {
            left,
            right: side,
            ..EdgeInsets::ZERO
        })
        .children(close)
        .align_items(AlignItems::Center)
        .radius(CornerRadius {
            top_left: corner,
            top_right: corner,
            ..CornerRadius::none()
        })
        .child(
            fitted_text(name, theme.text.body.size).text_color(if is_active {
                theme.colors.surface.on
            } else {
                theme.colors.muted.on
            }),
        )
}

/// The name of a key or a gamepad button.
pub fn key_cap(theme: &Theme, name: &str) -> Element {
    container()
        .padding(EdgeInsets::symmetric(theme.spacing.sm, 1.0))
        .border(floating_edge(theme))
        .radius(CornerRadius::all(theme.spacing.xs))
        .child(caption(theme, name))
}
