//! The playground's design system: a dense, quiet tool interface. A page takes
//! every color, font size, distance and corner from the [`Theme`] made here, and
//! never sets its own.
//!
//! - **Layers are close in brightness.** The canvas is darkest, panels are a step
//!   lighter and controls another. Hairlines divide panels, and nothing else has a
//!   border but what floats over the page.
//! - **One accent.** Soft green marks focus, what is chosen and the main action.
//! - **Two weights.** Text is Regular at 13, and 12 for what is secondary.
//!   Headings are Medium.
//! - **Panels.** A page is panels side by side, each with a tab at its top, as in the
//!   editor.
//! - **One height.** Every row and control is [`CONTROL_HEIGHT`] high.

use calyx_ui::{
    button, checkbox, column, container, icon_button, image, progress_bar, row, sized_box, text,
    AlignItems, Border, Borders, ColorRole, ColorRoles, CornerRadius, Corners, Easing, EdgeInsets,
    Element, Motion, PointerEventKind, Spacing, StateLook, TextStyle, Theme, Transition, UiColor,
    UiFont, UiLength, UiPoint, UiSize, WidgetLook,
};

use crate::icons::LARGE;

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

/// The letters X, Y, Z and W in the fields of a vector.
const AXES: [UiColor; 4] = [
    UiColor::rgba(238, 118, 104, 255),
    UiColor::rgba(134, 205, 112, 255),
    UiColor::rgba(112, 168, 240, 255),
    QUIET,
];

/// How high a row, a button and a field are.
pub const CONTROL_HEIGHT: f32 = 28.0;
/// Between the rows of a list, so that their fills do not touch.
pub const ROW_GAP: f32 = 2.0;
/// How high the strip of tabs at the top of a panel is.
pub const TAB_STRIP: f32 = 34.0;
/// How far the content of a panel is from its sides.
pub const PANEL_MARGIN: f32 = 14.0;
/// The box of a checkbox has sharper corners than other controls.
const CHECK_CORNER: f32 = 2.5;
/// The view the sizes are made for. A larger one scales them up.
const REFERENCE: UiSize = UiSize::new(1440.0, 900.0);

/// How fast a widget goes from one state to another.
const STATE_CHANGE: Transition = Transition::new(0.1, Easing::EaseOut);

/// The colors of the two teams of a game.
pub const BLUE_TEAM: UiColor = UiColor::rgba(91, 157, 214, 255);
pub const RED_TEAM: UiColor = UiColor::rgba(217, 105, 79, 255);

/// How a dialog comes and goes.
pub const DIALOG_MOTION: Motion = Motion::new(Transition::new(0.16, Easing::EaseOut))
    .opacity(0.0)
    .scale(0.96);
/// How small things that float come and go, such as a list or a tooltip.
pub const POPUP_MOTION: Motion = Motion::new(Transition::new(0.12, Easing::EaseOut))
    .opacity(0.0)
    .offset(UiPoint::new(0.0, 4.0));

/// The design system. Its sizes grow in a view larger than the one they are made for.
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
    let mut theme = Theme::new(colors).scaled_to(REFERENCE, 1.0);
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
        thin: 1.0,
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

/// The design system in other `colors`. The engine makes the looks of the widgets
/// from them, and the sizes stay the same.
pub fn recolored(colors: ColorRoles) -> Theme {
    let own = theme();
    let (text, quiet) = (colors.surface.on, colors.muted.on);
    let mut theme = Theme {
        spacing: own.spacing,
        corners: own.corners,
        borders: own.borders,
        scale: own.scale,
        ..Theme::new(colors)
    };
    theme.text.display = own.text.display.colored(text);
    theme.text.title = own.text.title.colored(text);
    theme.text.body = own.text.body.colored(text);
    theme.text.label = own.text.label.colored(text);
    theme.text.caption = own.text.caption.colored(quiet);
    theme.eased(STATE_CHANGE)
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

/// A square button with an icon and no box.
pub fn tool(theme: &Theme, icon: &str) -> Element {
    let side = UiLength::Px(CONTROL_HEIGHT);
    icon_button(icon)
        .look(quiet_look(theme))
        .width(side)
        .height(side)
        .padding(EdgeInsets::all(theme.spacing.sm))
}

/// One of a few options side by side.
pub fn choice(theme: &Theme, id: &str, name: &str, is_chosen: bool) -> Element {
    button(name)
        .id(id)
        .look(theme.buttons.choice)
        .selected(is_chosen)
        .height(UiLength::Px(CONTROL_HEIGHT))
        .padding(EdgeInsets::symmetric(10.0, 0.0))
}

/// Content that lies a step above the page.
pub fn tile(theme: &Theme, content: Element) -> Element {
    container()
        .background(theme.colors.muted.color)
        .radius(CornerRadius::all(theme.corners.sm))
        .padding(EdgeInsets::all(theme.spacing.lg))
        .child(content)
}

/// A panel that floats over a picture.
pub fn floating(theme: &Theme) -> Element {
    column()
        .background(theme.colors.surface.color.with_alpha(0.92))
        .border(floating_edge(theme))
        .radius(CornerRadius::all(theme.corners.md))
        .padding(EdgeInsets::all(theme.spacing.lg))
}

/// A line across the parent.
pub fn hairline(theme: &Theme) -> Element {
    sized_box()
        .width(UiLength::Fill)
        .height(UiLength::Px(theme.borders.thin))
        .flex_shrink(0.0)
        .background(theme.colors.border)
}

/// A round sample of a color, before the name of what has it.
pub fn swatch(color: UiColor) -> Element {
    let side = 16.0;
    sized_box()
        .width(UiLength::Px(side))
        .height(UiLength::Px(side))
        .flex_shrink(0.0)
        .radius(CornerRadius::all(side * 0.5))
        .background(color)
}

/// A control beside its name, which is `name_width` wide.
pub fn property(theme: &Theme, name: &str, name_width: f32, control: Element) -> Element {
    row().width(UiLength::Fill).gap(theme.spacing.md).children([
        quiet(theme, name)
            .width(UiLength::Px(name_width))
            .height(UiLength::Px(CONTROL_HEIGHT))
            .flex_shrink(0.0)
            .text_anchor(calyx_ui::Anchor::CenterLeft),
        control.width(UiLength::Fill),
    ])
}

/// A value beside its name, on one line with it.
pub fn fact(theme: &Theme, name: &str, name_width: f32, value: &str) -> Element {
    let value = text(value)
        .height(UiLength::Px(CONTROL_HEIGHT))
        .text_anchor(calyx_ui::Anchor::CenterLeft);
    property(theme, name, name_width, value)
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
        .child(text(name).text_color(if is_active {
            theme.colors.surface.on
        } else {
            theme.colors.muted.on
        }))
}

/// A thin bar that is `value` full, from 0 to 1.
pub fn meter(theme: &Theme, value: f32) -> Element {
    let height = 6.0;
    progress_bar(value, theme.colors.primary.color)
        .background(theme.slider.resting.background)
        .radius(CornerRadius::all(height * 0.5))
        .width(UiLength::Fill)
        .height(UiLength::Px(height))
}

/// The name of a key or a gamepad button.
pub fn key_cap(theme: &Theme, name: &str) -> Element {
    container()
        .padding(EdgeInsets::symmetric(theme.spacing.sm, 1.0))
        .border(floating_edge(theme))
        .radius(CornerRadius::all(theme.spacing.xs))
        .child(caption(theme, name))
}

/// A part of a page, as a panel of the editor: a tab with its name, a line that says
/// what it shows, and `content`.
pub fn part(theme: &Theme, name: &str, note: &str, content: Element) -> Element {
    panel_of(theme, name, about(theme, note, content))
}

fn about(theme: &Theme, note: &str, content: Element) -> Element {
    column()
        .width(UiLength::Fill)
        .gap(theme.spacing.lg)
        .children([
            caption(theme, note).width(UiLength::Fill).text_wrap(true),
            content,
        ])
}

fn panel_of(theme: &Theme, name: &str, content: Element) -> Element {
    let around = EdgeInsets {
        bottom: theme.spacing.xl,
        ..EdgeInsets::symmetric(PANEL_MARGIN, theme.spacing.lg)
    };
    column()
        .width(UiLength::Fill)
        .background(theme.colors.surface.color)
        .children([
            tab_strip(theme).child(tab(theme, name, true, None)),
            column()
                .width(UiLength::Fill)
                .padding(around)
                .child(content),
        ])
}

/// Makes `element`, which only shows something, take focus, so that a player
/// without a mouse can scroll to it.
pub fn readable(theme: &Theme, id: impl Into<String>, element: Element) -> Element {
    element
        .id(id.into())
        .radius(CornerRadius::all(theme.corners.sm))
}

/// A [`part`] without a widget of its own.
pub fn readable_part(theme: &Theme, name: &str, note: &str, content: Element) -> Element {
    let content = readable(theme, format!("part:{name}"), about(theme, note, content));
    panel_of(theme, name, content)
}
