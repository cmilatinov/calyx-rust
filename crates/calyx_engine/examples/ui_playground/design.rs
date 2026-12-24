//! The playground's design system. A page takes every color, font size,
//! distance and corner from the [`Theme`] made here, and never sets its own.
//!
//! - **Depth is brightness.** The view is darkest, panels are a step lighter and
//!   controls another. Only what the player types into or switches has a border.
//! - **One accent.** Green marks the main action, what is chosen and where focus
//!   is. Red only marks what deletes. Everything else is grey.
//! - **Five texts.** One display and one title are Bold, labels are Medium, and
//!   body text and captions are Regular.
//! - **Four-point steps.** Gaps and padding are 4, 8, 12, 16 or 24, and controls
//!   that stand side by side are [`CONTROL_HEIGHT`] high.

use calyx_engine::ui::{
    button, column, container, image, panel, progress_bar, row, text, Border, ColorRole,
    ColorRoles, CornerRadius, Corners, Easing, EdgeInsets, Element, Spacing, StateLook, TextStyle,
    Theme, Transition, UiColor, UiFont, UiLength, UiSize, WidgetLook,
};

/// Behind everything, and what the player types into.
const CANVAS: UiColor = UiColor::rgba(13, 17, 16, 255);
const PANEL: UiColor = UiColor::rgba(22, 27, 26, 255);
const RAISED: UiColor = UiColor::rgba(35, 42, 40, 255);
const RAISED_HOVER: UiColor = UiColor::rgba(46, 55, 52, 255);
const RAISED_PRESSED: UiColor = UiColor::rgba(58, 69, 65, 255);
/// The edge of a panel, which only just shows.
const HAIRLINE: UiColor = UiColor::rgba(33, 40, 38, 255);
/// The edge of a box the player types into or switches.
const EDGE: UiColor = UiColor::rgba(74, 87, 82, 255);

const TEXT: UiColor = UiColor::rgba(234, 240, 237, 255);
const QUIET: UiColor = UiColor::rgba(152, 166, 160, 255);
const FAINT: UiColor = UiColor::rgba(95, 108, 103, 255);

const ACCENT: UiColor = UiColor::rgba(111, 214, 160, 255);
const ACCENT_HOVER: UiColor = UiColor::rgba(144, 230, 184, 255);
const ACCENT_PRESSED: UiColor = UiColor::rgba(78, 176, 126, 255);
/// The fill of what is chosen.
const ACCENT_TINT: UiColor = UiColor::rgba(28, 51, 41, 255);
const ON_ACCENT: UiColor = UiColor::rgba(7, 24, 16, 255);

const RED: UiColor = UiColor::rgba(196, 62, 56, 255);
const RED_PRESSED: UiColor = UiColor::rgba(160, 46, 42, 255);
const RED_TEXT: UiColor = UiColor::rgba(245, 142, 134, 255);
const ON_RED: UiColor = UiColor::rgba(255, 243, 241, 255);

/// How high a button and a text field are, so that they line up in a row.
pub const CONTROL_HEIGHT: f32 = 40.0;
/// The side of an icon beside a line of text.
pub const ICON: f32 = 20.0;

/// How fast a widget goes from one state to another.
const STATE_CHANGE: Transition = Transition::new(0.14, Easing::EaseOut);

pub fn theme() -> Theme {
    let colors = ColorRoles {
        surface: ColorRole::new(PANEL, TEXT),
        muted: ColorRole::new(RAISED, QUIET),
        field: ColorRole::new(CANVAS, TEXT),
        primary: ColorRole::new(ACCENT, ON_ACCENT),
        secondary: ColorRole::new(RAISED, TEXT),
        destructive: ColorRole::new(RED, ON_RED),
        border: EDGE,
        ring: ACCENT,
    };
    let mut theme = Theme::new(colors).scaled_to(UiSize::new(1600.0, 900.0), 0.85);
    theme.colors.border = HAIRLINE;

    theme.text.display = TextStyle::new(UiFont::Bold, 34.0, TEXT);
    theme.text.title = TextStyle::new(UiFont::Bold, 20.0, TEXT);
    theme.text.body = TextStyle::new(UiFont::Regular, 16.0, TEXT);
    theme.text.label = TextStyle::new(UiFont::Medium, 16.0, TEXT);
    theme.text.caption = TextStyle::new(UiFont::Regular, 14.0, QUIET);
    theme.spacing = Spacing {
        xs: 4.0,
        sm: 8.0,
        md: 12.0,
        lg: 16.0,
        xl: 24.0,
    };
    theme.corners = Corners {
        sm: 6.0,
        md: 12.0,
        lg: 16.0,
    };

    let plain = |background, text| StateLook::new(background, text, UiColor::TRANSPARENT);
    let disabled = plain(PANEL.lerp(RAISED, 0.4), FAINT);
    let button = |resting, hovered, pressed| WidgetLook {
        resting,
        hovered,
        pressed,
        focused: resting,
        selected: resting,
        disabled,
        transition: Transition::NONE,
    };
    let buttons = &mut theme.buttons;
    buttons.primary = button(
        plain(ACCENT, ON_ACCENT),
        plain(ACCENT_HOVER, ON_ACCENT),
        plain(ACCENT_PRESSED, ON_ACCENT),
    );
    buttons.secondary = button(
        plain(RAISED, TEXT),
        plain(RAISED_HOVER, TEXT),
        plain(RAISED_PRESSED, TEXT),
    );
    buttons.destructive = button(
        plain(RAISED, RED_TEXT),
        plain(RED, ON_RED),
        plain(RED_PRESSED, ON_RED),
    );
    let chosen = plain(ACCENT_TINT, ACCENT);
    buttons.choice = WidgetLook {
        selected: chosen,
        disabled: plain(UiColor::TRANSPARENT, FAINT),
        ..button(
            plain(UiColor::TRANSPARENT, QUIET),
            plain(RAISED, TEXT),
            plain(RAISED_HOVER, TEXT),
        )
    };
    theme.list_row = WidgetLook {
        selected: plain(ACCENT_TINT, TEXT),
        ..buttons.choice
    };

    let field = |border| StateLook::new(CANVAS, TEXT, border);
    theme.text_field = WidgetLook {
        resting: field(EDGE),
        hovered: field(QUIET),
        pressed: field(ACCENT),
        focused: field(ACCENT),
        selected: field(ACCENT),
        disabled: StateLook::new(PANEL, FAINT, RAISED),
        transition: Transition::NONE,
    };
    theme.toggle = WidgetLook {
        resting: field(EDGE),
        hovered: field(TEXT),
        pressed: StateLook::new(RAISED_PRESSED, TEXT, TEXT),
        focused: field(EDGE),
        selected: StateLook::new(ACCENT_TINT, TEXT, ACCENT),
        disabled: StateLook::new(PANEL, FAINT, RAISED_HOVER),
        transition: Transition::NONE,
    };
    let slider = |fill| StateLook::new(RAISED_HOVER, fill, UiColor::TRANSPARENT);
    theme.slider = WidgetLook {
        disabled: StateLook::new(RAISED, FAINT, UiColor::TRANSPARENT),
        ..button(slider(ACCENT), slider(ACCENT_HOVER), slider(ACCENT_PRESSED))
    };
    theme.tooltip.background = RAISED;
    theme.tooltip.border = EDGE;
    theme.dialog.border = RAISED_HOVER;
    theme.scroll_bar.color = QUIET.with_alpha(0.4);
    theme.selection = ACCENT.with_alpha(0.32);
    theme.eased(STATE_CHANGE)
}

/// The look of a panel that is one large button.
pub fn card_look(theme: &Theme) -> WidgetLook {
    let hairline = theme.colors.border;
    let look = |background| StateLook::new(background, theme.colors.surface.on, hairline);
    WidgetLook {
        resting: look(theme.colors.surface.color),
        hovered: look(
            theme
                .colors
                .surface
                .color
                .lerp(theme.colors.muted.color, 0.6),
        ),
        pressed: look(theme.colors.muted.color),
        focused: look(theme.colors.surface.color),
        ..theme.buttons.secondary
    }
}

pub fn title(theme: &Theme, value: impl Into<String>) -> Element {
    text(value).text_style(theme.text.title)
}

pub fn label(theme: &Theme, value: impl Into<String>) -> Element {
    text(value).text_style(theme.text.label)
}

pub fn caption(theme: &Theme, value: impl Into<String>) -> Element {
    text(value).text_style(theme.text.caption)
}

pub fn icon(name: &str, color: UiColor) -> Element {
    let side = UiLength::Px(ICON);
    image(name).width(side).height(side).text_color(color)
}

/// A panel with a title and a line that says what it shows.
pub fn section(theme: &Theme, name: &str, note: &str) -> Element {
    let note = caption(theme, note).width(UiLength::Fill).text_wrap(true);
    let heading = column()
        .width(UiLength::Fill)
        .gap(theme.spacing.xs)
        .children([title(theme, name), note]);
    panel().child(heading)
}

/// A control under its name, with its value at the right when it has one.
pub fn setting(theme: &Theme, name: &str, value: Option<String>, control: Element) -> Element {
    let name = caption(theme, name).width(UiLength::Fill);
    let value = value.map(|value| caption(theme, value).text_color(theme.colors.surface.on));
    column()
        .width(UiLength::Fill)
        .gap(theme.spacing.sm)
        .children([
            row().width(UiLength::Fill).child(name).children(value),
            control,
        ])
}

/// Options side by side in one groove, as wide as each other. Each is an id and
/// a label, and the one whose id is `chosen` is marked.
pub fn segments(theme: &Theme, chosen: &str, options: &[(&str, &str)]) -> Element {
    let inset = theme.spacing.xs;
    let options = options.iter().map(|&(id, name)| {
        button(name)
            .id(id)
            .look(theme.buttons.choice)
            .selected(id == chosen)
            .padding(EdgeInsets::all(inset))
            .radius(CornerRadius::all(theme.corners.sm - 1.0))
            .width(UiLength::Fill)
            .flex_basis(UiLength::Px(0.0))
            .height(UiLength::Fill)
    });
    row()
        .width(UiLength::Fill)
        .height(UiLength::Px(CONTROL_HEIGHT))
        .gap(inset)
        .padding(EdgeInsets::all(3.0))
        .background(theme.colors.field.color)
        .radius(CornerRadius::all(theme.corners.sm + 2.0))
        .children(options)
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
        .padding(EdgeInsets::symmetric(6.0, 1.0))
        .border(Border::solid(
            theme.text_field.resting.border,
            theme.borders.thin,
        ))
        .radius(CornerRadius::all(theme.spacing.xs))
        .child(caption(theme, name))
}
