//! A game's design system as plain data: colors by role, text styles by role,
//! sizes, and how each widget looks in each of its states.
//!
//! A theme holds only values, no references and no functions, so a HUD frame
//! copies it out of the project's library and keeps nothing of it.

use serde::{Deserialize, Serialize};

use super::geometry::{EdgeInsets, UiSize};
use super::style::{AlignItems, Anchor, Border, CornerRadius, Style, UiColor, UiLength};
use super::text::UiFont;
use super::transition::Transition;

/// The smallest scale a HUD can have, so that no view size makes it vanish.
const SMALLEST_SCALE: f32 = 0.05;
/// How far a fill moves to the color of its text under the pointer.
const HOVER_SHADE: f32 = 0.14;
/// How much of the primary color the row of a chosen option has.
const CHOSEN_TINT: f32 = 0.17;
/// How much more of it the row has while it is marked too.
const MARKED_TINT: f32 = 0.16;
/// The space between two rows of an option list, so that their fills do not touch.
const OPTION_GAP: f32 = 2.0;
/// How far a fill moves to the color of its text while it is pressed.
const PRESSED_SHADE: f32 = 0.28;
/// How far the text of a disabled widget fades into its fill.
const DISABLED_FADE: f32 = 0.4;
/// How strongly the primary color fills the space behind selected text.
const SELECTION_ALPHA: f32 = 0.5;
/// How strong the body text color of a scrollbar is.
const SCROLL_BAR_ALPHA: f32 = 0.43;

/// A corner radius that makes every widget round, as painting limits a radius to
/// half the height.
const ROUND: f32 = 255.0;

/// The colors of the letters X, Y and Z.
const AXIS_COLORS: [UiColor; 3] = [
    UiColor::rgba(226, 125, 116, 255),
    UiColor::rgba(147, 207, 142, 255),
    UiColor::rgba(120, 169, 226, 255),
];

/// How strongly a dialog darkens what is under it.
const DIALOG_DIM_ALPHA: f32 = 0.6;

/// A fill and the color of the text on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ColorRole {
    pub color: UiColor,
    /// The color of text on `color`.
    pub on: UiColor,
}

impl ColorRole {
    pub const fn new(color: UiColor, on: UiColor) -> Self {
        Self { color, on }
    }

    /// The fill, `amount` of the way to the color of its text.
    fn shade(self, amount: f32) -> UiColor {
        self.color.lerp(self.on, amount)
    }
}

/// The colors of a HUD by what they are for. [`Theme::new`] makes the text
/// styles and the widget looks from them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColorRoles {
    /// Panels, and the body text on them.
    pub surface: ColorRole,
    /// A fill that stands out a little from the surface, such as a chosen
    /// option, and quiet text.
    pub muted: ColorRole,
    /// What the player types into.
    pub field: ColorRole,
    /// The main action, and accents.
    pub primary: ColorRole,
    /// An action that stands back from the main one.
    pub secondary: ColorRole,
    /// An action that declines or deletes something.
    pub destructive: ColorRole,
    /// The border of panels and widgets.
    pub border: UiColor,
    /// The mark of keyboard focus, and the border of what is chosen.
    pub ring: UiColor,
}

impl Default for ColorRoles {
    fn default() -> Self {
        let text = UiColor::rgba(232, 238, 241, 255);
        Self {
            surface: ColorRole::new(UiColor::rgba(18, 22, 24, 255), text),
            muted: ColorRole::new(
                UiColor::rgba(38, 50, 60, 255),
                UiColor::rgba(152, 166, 174, 255),
            ),
            field: ColorRole::new(UiColor::rgba(10, 12, 16, 255), text),
            primary: ColorRole::new(
                UiColor::rgba(88, 166, 255, 255),
                UiColor::rgba(8, 18, 30, 255),
            ),
            secondary: ColorRole::new(UiColor::rgba(46, 56, 61, 255), text),
            destructive: ColorRole::new(
                UiColor::rgba(190, 58, 52, 255),
                UiColor::rgba(255, 240, 238, 255),
            ),
            border: UiColor::rgba(105, 124, 132, 255),
            ring: UiColor::rgba(255, 255, 255, 220),
        }
    }
}

impl ColorRoles {
    /// A widget filled with `role`, which may be a role of the game's own.
    pub fn filled(&self, role: ColorRole) -> WidgetLook {
        let filled = |color| StateLook::new(color, role.on, color);
        let hovered = filled(role.shade(HOVER_SHADE));
        WidgetLook {
            resting: filled(role.color),
            hovered,
            pressed: filled(role.shade(PRESSED_SHADE)),
            focused: hovered,
            selected: StateLook::new(role.color, role.on, self.ring),
            disabled: self.disabled(),
            transition: Transition::NONE,
        }
    }

    /// The same for every widget, so that no role stands out while disabled.
    fn disabled(&self) -> StateLook {
        let text = self.muted.on.lerp(self.surface.color, DISABLED_FADE);
        StateLook::new(self.surface.color, text, self.muted.color)
    }

    fn secondary(&self) -> WidgetLook {
        let mut look = self.filled(self.secondary);
        look.resting.border = self.border;
        look
    }

    /// Looks like a secondary action until the player points at it.
    fn destructive(&self) -> WidgetLook {
        WidgetLook {
            resting: self.secondary().resting,
            ..self.filled(self.destructive)
        }
    }

    fn choice(&self) -> WidgetLook {
        let chosen = ColorRole::new(self.muted.color, self.surface.on);
        WidgetLook {
            resting: StateLook::new(self.surface.color, self.surface.on, self.border),
            ..self.filled(chosen)
        }
    }

    /// A box in the color of a field, whose mark has the color of its border.
    fn toggle(&self) -> WidgetLook {
        let toggle = |border| StateLook::new(self.field.color, self.surface.on, border);
        let disabled = self.disabled();
        WidgetLook {
            resting: toggle(self.border),
            hovered: toggle(self.surface.on),
            pressed: StateLook::new(self.muted.color, self.surface.on, self.primary.color),
            focused: toggle(self.surface.on),
            selected: toggle(self.primary.color),
            disabled: StateLook {
                border: disabled.text,
                ..disabled
            },
            transition: Transition::NONE,
        }
    }

    fn slider(&self) -> WidgetLook {
        let slider = |color| StateLook::new(self.muted.color, color, self.muted.color);
        let hovered = slider(self.primary.shade(HOVER_SHADE));
        WidgetLook {
            resting: slider(self.primary.color),
            hovered,
            pressed: slider(self.primary.shade(PRESSED_SHADE)),
            focused: hovered,
            selected: slider(self.primary.color),
            disabled: self.disabled(),
            transition: Transition::NONE,
        }
    }

    fn split_line(&self) -> WidgetLook {
        let line = |color| StateLook::new(color, self.surface.on, UiColor::TRANSPARENT);
        let lit = line(self.primary.color);
        WidgetLook {
            resting: line(self.border),
            hovered: lit,
            pressed: lit,
            focused: lit,
            selected: lit,
            disabled: line(self.border),
            transition: Transition::NONE,
        }
    }

    /// Part of the surface until the player points at it or it is selected.
    fn list_row(&self) -> WidgetLook {
        let on_surface = |look: StateLook| StateLook {
            background: UiColor::TRANSPARENT,
            border: UiColor::TRANSPARENT,
            ..look
        };
        let choice = self.choice();
        WidgetLook {
            resting: on_surface(choice.resting),
            disabled: on_surface(choice.disabled),
            ..choice
        }
    }

    /// A chosen option has some of the primary color, which tells it from a marked one.
    fn option(&self) -> WidgetLook {
        let filled = |color| StateLook::new(color, self.surface.on, UiColor::TRANSPARENT);
        let mut look = self.list_row();
        look.hovered = filled(self.muted.shade(HOVER_SHADE));
        look.focused = look.hovered;
        look.pressed = filled(self.muted.shade(PRESSED_SHADE));
        look.selected = filled(self.surface.color.lerp(self.primary.color, CHOSEN_TINT));
        look
    }

    fn text_field(&self) -> WidgetLook {
        let field = |border| StateLook::new(self.field.color, self.field.on, border);
        WidgetLook {
            resting: field(self.border),
            hovered: field(self.muted.on),
            pressed: field(self.ring),
            focused: field(self.ring),
            selected: field(self.ring),
            disabled: self.disabled(),
            transition: Transition::NONE,
        }
    }
}

/// The font, size and color of a text.
///
/// ```ignore
/// const SCORE: TextStyle = TextStyle::new(UiFont::Bold, 40.0, UiColor::WHITE);
/// text("3 : 1").text_style(SCORE)
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TextStyle {
    pub font: UiFont,
    pub size: f32,
    pub color: UiColor,
}

impl WidgetLook {
    /// The look of an option that is chosen and marked, with more of the color
    /// `primary`.
    pub(super) fn selected_and_marked(&self, primary: UiColor) -> StateLook {
        StateLook {
            background: self.selected.background.lerp(primary, MARKED_TINT),
            ..self.selected
        }
    }
}

impl TextStyle {
    pub const fn new(font: UiFont, size: f32, color: UiColor) -> Self {
        Self { font, size, color }
    }

    /// The same text in another color.
    pub const fn colored(self, color: UiColor) -> Self {
        Self { color, ..self }
    }
}

/// The text styles of a HUD by what the text is for.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextStyles {
    /// The headline of a whole screen.
    pub display: TextStyle,
    /// The title of a panel or a dialog.
    pub title: TextStyle,
    /// Every text that sets nothing else.
    pub body: TextStyle,
    /// A name or a count. Buttons use its font and size, in the color of
    /// their look.
    pub label: TextStyle,
    /// Notes, hints and column headers.
    pub caption: TextStyle,
}

impl TextStyles {
    /// The default fonts and sizes in the colors of `colors`.
    pub fn new(colors: &ColorRoles) -> Self {
        let (text, quiet) = (colors.surface.on, colors.muted.on);
        Self {
            display: TextStyle::new(UiFont::Bold, 34.0, text),
            title: TextStyle::new(UiFont::Bold, 22.0, text),
            body: TextStyle::new(UiFont::Regular, 16.0, text),
            label: TextStyle::new(UiFont::Bold, 16.0, text),
            caption: TextStyle::new(UiFont::Regular, 13.0, quiet),
        }
    }
}

impl Default for TextStyles {
    fn default() -> Self {
        Self::new(&ColorRoles::default())
    }
}

/// The distances of a HUD, for gaps, padding and margins. A button
/// and a [`ListRow`](super::ListRow) are padded by `lg` and `md`, a text field
/// by `md` and `sm` with `md` between its parts, and a [`panel`](super::panel)
/// by `xl`. The label of a
/// checkbox or a radio button is `md` from its box.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spacing {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
}

impl Default for Spacing {
    fn default() -> Self {
        Self {
            xs: 2.0,
            sm: 4.0,
            md: 8.0,
            lg: 16.0,
            xl: 24.0,
        }
    }
}

/// The corner radii of a HUD. Panels use `md`, and the other widgets `sm`, such
/// as the box of a checkbox. Radio buttons and sliders are round.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Corners {
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
}

impl Default for Corners {
    fn default() -> Self {
        Self {
            sm: 4.0,
            md: 8.0,
            lg: 12.0,
        }
    }
}

/// The border widths of a HUD.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Borders {
    /// Panels and widgets.
    pub thin: f32,
    /// The border of a selected widget, and the ring of keyboard focus.
    pub thick: f32,
}

impl Default for Borders {
    fn default() -> Self {
        Self {
            thin: 1.0,
            thick: 2.0,
        }
    }
}

/// The colors of a widget in one of its states.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StateLook {
    pub background: UiColor,
    pub text: UiColor,
    pub border: UiColor,
}

impl StateLook {
    pub const fn new(background: UiColor, text: UiColor, border: UiColor) -> Self {
        Self {
            background,
            text,
            border,
        }
    }
}

/// How a widget looks in each of its states. A disabled widget only ever has
/// its disabled look. A selected one keeps its selected look until it is
/// pressed. Otherwise pressed goes before focused, and focused before hovered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WidgetLook {
    pub resting: StateLook,
    pub hovered: StateLook,
    pub pressed: StateLook,
    pub focused: StateLook,
    pub selected: StateLook,
    pub disabled: StateLook,
    /// How the widget changes from one state to another, unless its element
    /// sets a transition. Without one it changes at once.
    pub transition: Transition,
}

/// The looks of the button roles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ButtonLooks {
    /// The main action of a screen.
    pub primary: WidgetLook,
    /// An action that stands back, and every button without a look of its own.
    pub secondary: WidgetLook,
    /// An action that declines or deletes something. It shows its color once
    /// the player points at it.
    pub destructive: WidgetLook,
    /// One of several options, where the chosen one is
    /// [`selected`](super::Element::selected).
    pub choice: WidgetLook,
}

/// How the scrollbar of a [`ScrollArea`](super::ScrollArea) looks. It is
/// stronger while the pointer is on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScrollBarLook {
    pub width: f32,
    pub color: UiColor,
}

/// The colors of a box that has no states.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PanelLook {
    pub background: UiColor,
    pub border: UiColor,
}

/// How large a HUD is in views of different sizes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum HudScale {
    /// The same size in every view.
    #[default]
    Fixed,
    /// As large as in the design at a view of `reference` size, and larger or
    /// smaller with the view, but never below `min` times that size.
    ToView { reference: UiSize, min: f32 },
}

/// A game's design system. A HUD component returns it from
/// `ComponentHud::theme`, and its
/// `build_hud` reads it back with [`UiContext::theme`](super::UiContext::theme).
///
/// ```ignore
/// fn game_theme() -> Theme {
///     let colors = ColorRoles {
///         primary: ColorRole::new(GOLD, INK),
///         ..Default::default()
///     };
///     let mut theme = Theme::new(colors).scaled_to(UiSize::new(1920.0, 1080.0), 0.6);
///     theme.text.title.size = 28.0;
///     theme.buttons.primary.hovered.border = UiColor::WHITE;
///     theme
/// }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Theme {
    pub colors: ColorRoles,
    pub text: TextStyles,
    pub spacing: Spacing,
    pub corners: Corners,
    pub borders: Borders,
    pub buttons: ButtonLooks,
    pub text_field: WidgetLook,
    pub list_row: WidgetLook,
    /// The rows of an [`OptionList`](super::OptionList). The marked one has the hovered
    /// look, and the chosen ones the selected look.
    pub option: WidgetLook,
    /// The space between two of those rows. It is painted as whole pixels.
    pub option_gap: f32,
    pub scroll_bar: ScrollBarLook,
    /// The panel of a [`Dialog`](super::Dialog).
    pub dialog: PanelLook,
    /// Laid over the view under a dialog.
    pub dialog_dim: UiColor,
    /// The panel of a [`Popover`](super::Popover) and a [`Menu`](super::Menu),
    /// whose items have the `list_row` look.
    pub popover: PanelLook,
    /// The panel of a [`tooltip`](super::Element::tooltip).
    pub tooltip: PanelLook,
    /// A [`checkbox`](super::checkbox) and a
    /// [`radio_button`](super::radio_button). The background and the border are
    /// those of the box, the mark has the color of the border, and the text is
    /// the label. One that is on has the selected look.
    pub toggle: WidgetLook,
    /// A [`Slider`](super::Slider). The background and the border are those of
    /// the track. The text color fills the thumb and the track before it.
    pub slider: WidgetLook,
    /// A line between the panes of a [`Split`](super::Split), in the color of the
    /// background. It is as wide as a thin border, and wider under the pointer.
    pub split_line: WidgetLook,
    /// The letters X, Y, Z and W in the fields of a
    /// [`VectorField`](super::VectorField): red, green, blue and quiet text.
    pub axes: [UiColor; 4],
    /// The fill behind selected text.
    pub selection: UiColor,
    pub scale: HudScale,
}

impl Default for Theme {
    fn default() -> Self {
        Self::new(ColorRoles::default())
    }
}

impl Theme {
    /// The default sizes, with text styles and widget looks made from
    /// `colors`. Changing `colors` later changes none of them. It does change
    /// panels and the focus ring, which have no look of their own.
    pub fn new(colors: ColorRoles) -> Self {
        let [x, y, z] = AXIS_COLORS;
        Self {
            text: TextStyles::new(&colors),
            spacing: Spacing::default(),
            corners: Corners::default(),
            borders: Borders::default(),
            buttons: ButtonLooks {
                primary: colors.filled(colors.primary),
                secondary: colors.secondary(),
                destructive: colors.destructive(),
                choice: colors.choice(),
            },
            text_field: colors.text_field(),
            list_row: colors.list_row(),
            option: colors.option(),
            option_gap: OPTION_GAP,
            scroll_bar: ScrollBarLook {
                width: 6.0,
                color: colors.surface.on.with_alpha(SCROLL_BAR_ALPHA),
            },
            toggle: colors.toggle(),
            slider: colors.slider(),
            split_line: colors.split_line(),
            dialog: PanelLook {
                background: colors.surface.color,
                border: colors.border,
            },
            dialog_dim: UiColor::BLACK.with_alpha(DIALOG_DIM_ALPHA),
            popover: PanelLook {
                background: colors.surface.color,
                border: colors.border,
            },
            tooltip: PanelLook {
                background: colors.muted.color,
                border: colors.border,
            },
            axes: [x, y, z, colors.muted.on],
            selection: colors.primary.color.with_alpha(SELECTION_ALPHA),
            scale: HudScale::Fixed,
            colors,
        }
    }

    /// Scales the HUD with the view: sizes are as written in a view of
    /// `reference` size, and at least `min` times that in a smaller one.
    pub fn scaled_to(mut self, reference: UiSize, min: f32) -> Self {
        self.scale = HudScale::ToView { reference, min };
        self
    }

    /// Eases every widget from state to state with `transition`. Set the
    /// `transition` of a [`WidgetLook`] to have another in one of them.
    pub fn eased(mut self, transition: Transition) -> Self {
        let buttons = &mut self.buttons;
        for look in [
            &mut buttons.primary,
            &mut buttons.secondary,
            &mut buttons.destructive,
            &mut buttons.choice,
            &mut self.text_field,
            &mut self.list_row,
            &mut self.option,
            &mut self.toggle,
            &mut self.slider,
            &mut self.split_line,
        ] {
            look.transition = transition;
        }
        self
    }

    /// How many points of a view of size `view` one unit of the HUD takes.
    pub fn scale_in(&self, view: UiSize) -> f32 {
        let HudScale::ToView { reference, min } = self.scale else {
            return 1.0;
        };
        let fit = (view.width / reference.width).min(view.height / reference.height);
        if fit.is_finite() {
            fit.max(min).max(SMALLEST_SCALE)
        } else {
            1.0
        }
    }

    /// The style `kind` has before its element's own styles and its look.
    pub(super) fn base_style(&self, kind: WidgetKind) -> Style {
        let Spacing { sm, md, lg, xl, .. } = self.spacing;
        let text = match kind {
            WidgetKind::Button | WidgetKind::IconButton | WidgetKind::FieldButton => {
                self.text.label
            }
            _ => self.text.body,
        };
        let mut style = Style {
            text_color: text.color,
            font: text.font,
            font_size: text.size,
            ..Style::default()
        };
        if kind != WidgetKind::Plain {
            style.radius = CornerRadius::all(self.corners.sm);
        }
        match kind {
            WidgetKind::Plain => {}
            WidgetKind::Panel | WidgetKind::Dialog => {
                let look = if kind == WidgetKind::Dialog {
                    style.anchor = Anchor::Center;
                    style.margin = EdgeInsets::all(lg);
                    self.dialog
                } else {
                    PanelLook {
                        background: self.colors.surface.color,
                        border: self.colors.border,
                    }
                };
                style.background = look.background;
                style.border = Border::solid(look.border, self.borders.thin);
                style.radius = CornerRadius::all(self.corners.md);
                style.padding = EdgeInsets::all(xl);
                style.gap = lg;
            }
            WidgetKind::Popover | WidgetKind::Menu => {
                let menu = kind == WidgetKind::Menu;
                style.background = self.popover.background;
                style.border = Border::solid(self.popover.border, self.borders.thin);
                style.radius = CornerRadius::all(self.corners.md);
                style.padding = EdgeInsets::all(if menu { sm } else { md });
                style.margin = EdgeInsets::all(sm);
                style.gap = if menu { 0.0 } else { md };
            }
            WidgetKind::MenuItem => {
                style.width = UiLength::Fill;
                style.padding = EdgeInsets::symmetric(md, sm);
                style.gap = md;
                style.text_anchor = Anchor::CenterLeft;
            }
            WidgetKind::MenuSeparator => {
                style.width = UiLength::Fill;
                style.height = UiLength::Px(self.borders.thin);
                style.margin = EdgeInsets::symmetric(0.0, sm);
                style.background = self.popover.border;
                style.radius = CornerRadius::none();
            }
            WidgetKind::Tooltip => {
                style.background = self.tooltip.background;
                style.border = Border::solid(self.tooltip.border, self.borders.thin);
                style.padding = EdgeInsets::symmetric(lg, md);
                style.margin = EdgeInsets::all(md);
            }
            WidgetKind::Button => {
                style.padding = EdgeInsets::symmetric(lg, md);
                style.gap = md;
                style.text_anchor = Anchor::Center;
            }
            WidgetKind::IconButton => {
                style.padding = EdgeInsets::all(md);
                style.text_anchor = Anchor::Center;
            }
            WidgetKind::FieldButton => {
                style.padding = EdgeInsets::symmetric(md, sm);
                style.gap = md;
                style.align_items = AlignItems::Center;
                style.text_anchor = Anchor::CenterLeft;
            }
            WidgetKind::Option => {
                style.padding = EdgeInsets::symmetric(md, 0.0);
                style.gap = md;
                style.align_items = AlignItems::Center;
                // It lies close to the corners of the list.
                style.radius = CornerRadius::all((self.corners.sm - self.borders.thin).max(0.0));
            }
            WidgetKind::ColorSwatch => {
                style.border = Border::solid(self.colors.border, self.borders.thin);
                style.clip = true;
            }
            WidgetKind::ColorPart => {
                style.border = Border::solid(self.colors.border, self.borders.thin);
            }
            WidgetKind::TextField | WidgetKind::NumberField => {
                style.padding = EdgeInsets::symmetric(md, sm);
                style.gap = md;
                style.align_items = AlignItems::Center;
            }
            WidgetKind::ListRow => {
                style.padding = EdgeInsets::symmetric(lg, md);
                style.gap = lg;
                style.align_items = AlignItems::Center;
            }
            WidgetKind::Checkbox | WidgetKind::RadioButton => {
                style.gap = md;
                style.text_anchor = Anchor::CenterLeft;
            }
            WidgetKind::Split => style.gap = sm,
            WidgetKind::SplitLine => style.radius = CornerRadius::none(),
            WidgetKind::Slider => {}
        }
        if matches!(kind, WidgetKind::RadioButton | WidgetKind::Slider) {
            style.radius = CornerRadius::all(ROUND);
        }
        style
    }

    /// The look `kind` has when its element has none of its own.
    pub(super) fn default_look(&self, kind: WidgetKind) -> Option<&WidgetLook> {
        match kind {
            WidgetKind::Plain
            | WidgetKind::Panel
            | WidgetKind::Dialog
            | WidgetKind::Popover
            | WidgetKind::Menu
            | WidgetKind::MenuSeparator
            | WidgetKind::Tooltip
            | WidgetKind::Split
            | WidgetKind::ColorSwatch
            | WidgetKind::ColorPart => None,
            WidgetKind::Button | WidgetKind::IconButton | WidgetKind::FieldButton => {
                Some(&self.buttons.secondary)
            }
            WidgetKind::ListRow | WidgetKind::MenuItem => Some(&self.list_row),
            WidgetKind::Option => Some(&self.option),
            WidgetKind::TextField | WidgetKind::NumberField => Some(&self.text_field),
            WidgetKind::Checkbox | WidgetKind::RadioButton => Some(&self.toggle),
            WidgetKind::Slider => Some(&self.slider),
            WidgetKind::SplitLine => Some(&self.split_line),
        }
    }
}

/// Which of the theme's defaults an element starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WidgetKind {
    /// A text, a container or a widget of the game, which has no look unless
    /// its element is given one.
    Plain,
    Panel,
    Dialog,
    Popover,
    /// A popover with menu items.
    Menu,
    MenuItem,
    MenuSeparator,
    Tooltip,
    Button,
    /// A button with an icon and no label.
    IconButton,
    TextField,
    NumberField,
    /// A button that shows the value it is for, such as a [`ColorField`](super::ColorField).
    FieldButton,
    ColorSwatch,
    /// The area or a bar of a color picker.
    ColorPart,
    /// A row of an option list.
    Option,
    ListRow,
    Checkbox,
    RadioButton,
    Slider,
    Split,
    SplitLine,
}

#[cfg(test)]
mod tests;
