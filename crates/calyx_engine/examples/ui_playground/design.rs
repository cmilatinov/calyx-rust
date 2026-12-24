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
//! - **One height.** Every row and control is [`CONTROL_HEIGHT`] high.

use calyx_engine::ui::{
    button, column, container, icon_button, image, progress_bar, row, sized_box, text, Border,
    ColorRole, ColorRoles, CornerRadius, Corners, Easing, EdgeInsets, Element, Spacing, StateLook,
    TextStyle, Theme, Transition, UiColor, UiFont, UiLength, UiSize, WidgetLook,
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
pub const DIM: UiColor = UiColor::rgba(12, 13, 12, 173);

const TEXT: UiColor = UiColor::rgba(232, 234, 231, 255);
const QUIET: UiColor = UiColor::rgba(163, 169, 164, 255);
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

/// How high a row, a button and a field are.
pub const CONTROL_HEIGHT: f32 = 28.0;
/// The view the sizes are made for. A larger one scales them up.
const REFERENCE: UiSize = UiSize::new(1440.0, 900.0);

/// How fast a widget goes from one state to another.
const STATE_CHANGE: Transition = Transition::new(0.1, Easing::EaseOut);

/// The design system in a view of size `view`, in points. Secondary text is as
/// large as the rest in a view smaller than the sizes are made for.
pub fn theme(view: UiSize) -> Theme {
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
    let is_small = view.width < REFERENCE.width || view.height < REFERENCE.height;
    let secondary = if is_small { 13.0 } else { 12.0 };
    theme.text.display = TextStyle::new(UiFont::Medium, 18.0, TEXT);
    theme.text.title = TextStyle::new(UiFont::Medium, 15.0, TEXT);
    theme.text.body = TextStyle::new(UiFont::Regular, 13.0, TEXT);
    theme.text.label = TextStyle::new(UiFont::Regular, 13.0, TEXT);
    theme.text.caption = TextStyle::new(UiFont::Regular, secondary, QUIET);
    theme.spacing = Spacing {
        xs: 4.0,
        sm: 6.0,
        md: 8.0,
        lg: 12.0,
        xl: 16.0,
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
        selected: plain(CHOSEN, TEXT),
        disabled: plain(UiColor::TRANSPARENT, FAINT),
        ..look(
            plain(UiColor::TRANSPARENT, TEXT),
            plain(RAISED, TEXT),
            plain(RAISED_PRESSED, TEXT),
        )
    };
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
    theme.dialog.border = RAISED_PRESSED;
    // The frame dims the page itself, as the list of a combobox is a dialog too.
    theme.dialog_dim = UiColor::TRANSPARENT;
    theme.scroll_bar.color = EDGE;
    theme.scroll_bar.width = 6.0;
    theme.selection = ACCENT.with_alpha(0.32);
    theme.eased(STATE_CHANGE)
}

/// The look of a button that shows no box until the pointer is on it.
pub fn quiet_look(theme: &Theme) -> WidgetLook {
    WidgetLook {
        selected: theme.buttons.choice.resting,
        ..theme.buttons.choice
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
        .padding(EdgeInsets::symmetric(theme.spacing.xs, 0.0))
        .border(floating_edge(theme))
        .radius(CornerRadius::all(theme.spacing.xs))
        .child(caption(theme, name))
}

/// A part of a page: a heading, a line that says what it shows, and `content`.
pub fn part(theme: &Theme, name: &str, note: &str, content: Element) -> Element {
    column()
        .width(UiLength::Fill)
        .gap(theme.spacing.lg)
        .children([
            column()
                .width(UiLength::Fill)
                .gap(theme.spacing.xs)
                .children([
                    title(theme, name),
                    quiet(theme, note).width(UiLength::Fill).text_wrap(true),
                ]),
            content,
        ])
}
