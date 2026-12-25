use super::context::UiContext;
use super::geometry::{EdgeInsets, UiPoint, UiRect, UiSize};
use super::layout::{GridColumns, LayoutNode};
use super::paint::PaintCommand;
use super::style::{Style, UiColor};
use super::text::PaintText;

/// Stable UI element identity.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ElementId(String);

impl ElementId {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for ElementId {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for ElementId {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

/// Layout behavior requested by a widget.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiLayoutKind {
    #[default]
    Leaf,
    Row,
    Column,
    Stack,
    Center,
    /// A row that goes on in a new line when one is full.
    WrappingRow,
    /// The columns of [`UiWidget::grid_columns`].
    Grid,
    /// The column of a [`ScrollArea`](super::scroll_area::ScrollArea).
    Scroll,
    /// The panes of a [`Split`](super::split::Split), and the lines between them.
    Split,
}

/// How an [`Element`](super::Element) lays out and paints. A game implements it for a widget of
/// its own and builds it with [`Element::new`](super::Element::new).
pub trait UiWidget: Send + Sync + 'static {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::Leaf
    }

    /// The size of what the widget paints itself, without its children and its
    /// padding. An element without a size of its own fits this and its
    /// children. `max` is the most space there can be for it.
    ///
    /// It must not depend on the style's colors, border, corners, opacity,
    /// outline or transform. A [transition](super::Transition) that changes only
    /// those paints without a new layout.
    ///
    /// With [`Style::text_wrap`] the layout calls this again when the element
    /// ends up narrower than the first answer. `max` then has its final width.
    fn content_size(&self, _ui: &UiContext, _style: &Style, _max: UiSize) -> UiSize {
        UiSize::ZERO
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>);

    /// The text field this widget is, when it is one. The runtime edits a
    /// focused text field with the keyboard.
    fn text_field(&self) -> Option<&super::text_field::TextFieldWidget> {
        None
    }

    /// The number field this widget is, when it is one. It is a text field too.
    fn number_field(&self) -> Option<&super::number_field::NumberFieldWidget> {
        None
    }

    /// The part of a color picker this widget is, when it is one.
    fn color_part(&self) -> Option<&super::color_picker::ColorPartWidget> {
        None
    }

    /// The list of options this widget is, when it is one. It is a popover too.
    fn option_list(&self) -> Option<&super::option_list::OptionListWidget> {
        None
    }

    /// The scroll area this widget is, when it is one. Its layout kind is
    /// [`UiLayoutKind::Scroll`].
    fn scroll_area(&self) -> Option<&super::scroll_area::ScrollAreaWidget> {
        None
    }

    /// The slider this widget is, when it is one. The runtime moves it with the
    /// pointer and the keyboard.
    fn slider(&self) -> Option<&super::slider::SliderWidget> {
        None
    }

    /// The split this widget is, when it is one. Its layout kind is
    /// [`UiLayoutKind::Split`].
    fn split(&self) -> Option<&super::split::SplitWidget> {
        None
    }

    /// The line of a split this widget is, when it is one. The runtime drags it.
    fn split_line(&self) -> Option<&super::split::SplitLineWidget> {
        None
    }

    /// The dialog this widget is, when it is one. Its element leaves the layout
    /// of its parent and lies in front of the HUD.
    fn dialog(&self) -> Option<&super::dialog::DialogWidget> {
        None
    }

    /// The popover this widget is, when it is one. Its element leaves the layout
    /// of its parent and lies beside it, in front of the HUD.
    fn popover(&self) -> Option<&super::popover::PopoverWidget> {
        None
    }

    /// Where the background and the border of the element are painted: over all
    /// of it, unless the widget has a smaller box, such as that of a checkbox.
    fn box_rect(&self, node: &LayoutNode) -> UiRect {
        node.rect
    }

    /// The columns to lay the children out in, when the layout kind is
    /// [`UiLayoutKind::Grid`].
    fn grid_columns(&self) -> Option<&GridColumns> {
        None
    }

    /// The smallest font size of a [`fitted_text`](super::fitted_text). When the element ends up
    /// too narrow for its content, the layout lowers its font size as far as this.
    fn min_font_size(&self) -> Option<f32> {
        None
    }
}

pub struct ContainerWidget;
pub struct RowWidget;
pub struct ColumnWidget;
pub struct StackWidget;
pub struct CenterWidget;
pub struct WrappingRowWidget;
pub struct SpacerWidget;
pub struct SizedBoxWidget;

pub struct GridWidget {
    pub columns: GridColumns,
}

pub struct TextWidget {
    pub text: String,
}

pub struct ImageWidget {
    pub texture: String,
}

pub struct ProgressBarWidget {
    pub value: f32,
    pub fill: UiColor,
}

pub struct CustomPaintWidget<F> {
    pub paint: F,
}

impl UiWidget for ContainerWidget {
    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

impl UiWidget for RowWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::Row
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

impl UiWidget for ColumnWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::Column
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

impl UiWidget for StackWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::Stack
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

impl UiWidget for CenterWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::Center
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

impl UiWidget for WrappingRowWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::WrappingRow
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

impl UiWidget for GridWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::Grid
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}

    fn grid_columns(&self) -> Option<&GridColumns> {
        Some(&self.columns)
    }
}

impl UiWidget for SpacerWidget {
    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

impl UiWidget for SizedBoxWidget {
    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

/// The size of `text` in `style`, which wraps at `max_width` when the style says so.
pub(super) fn text_size(ui: &UiContext, style: &Style, text: &str, max_width: f32) -> UiSize {
    if style.text_wrap {
        ui.measure_wrapped_text(style.font, style.font_size, text, max_width)
    } else {
        ui.measure_text(style.font, style.font_size, text)
    }
}

/// The space the border of `style` takes inside its box, for a widget that fills
/// the box and leaves the border in view.
pub(super) fn border_insets(style: &Style) -> EdgeInsets {
    let border = style.border;
    EdgeInsets::all(if border.is_visible() {
        border.width
    } else {
        0.0
    })
}

/// `text` in `style`, inside `rect`.
pub(super) fn text_paint(style: &Style, rect: UiRect, text: &str) -> PaintCommand {
    let (x, y) = style.text_anchor.fraction();
    let mut outline = style.text_outline;
    outline.color = outline.color.with_alpha(style.opacity);
    PaintCommand::Text(PaintText {
        position: UiPoint::new(
            rect.min.x + x * rect.width(),
            rect.min.y + y * rect.height(),
        ),
        text: text.to_owned(),
        font: style.font,
        font_size: style.font_size,
        scale: 1.0,
        color: style.text_color.with_alpha(style.opacity),
        anchor: style.text_anchor,
        max_width: Some(rect.width()),
        wrap: style.text_wrap,
        outline,
    })
}

impl UiWidget for TextWidget {
    fn content_size(&self, ui: &UiContext, style: &Style, max: UiSize) -> UiSize {
        text_size(ui, style, &self.text, max.width)
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        commands.push(text_paint(&node.style, node.content_rect, &self.text));
    }
}

impl UiWidget for ImageWidget {
    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        commands.push(PaintCommand::Image {
            rect: node.content_rect,
            texture: self.texture.clone(),
            tint: node.style.text_color.with_alpha(node.style.opacity),
            radius: node.style.radius,
        });
    }
}

impl UiWidget for ProgressBarWidget {
    fn content_size(&self, _ui: &UiContext, _style: &Style, max: UiSize) -> UiSize {
        UiSize::new(160.0_f32.min(max.width), 16.0_f32.min(max.height))
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        let room = node.content_rect.inset(border_insets(&node.style));
        let fill_rect = UiRect {
            max: UiPoint::new(
                room.min.x + room.width() * self.value.clamp(0.0, 1.0),
                room.max.y,
            ),
            ..room
        };
        commands.push(PaintCommand::FillRect {
            rect: fill_rect,
            color: self.fill.with_alpha(node.style.opacity),
            radius: node.style.radius,
        });
    }
}

impl<F> UiWidget for CustomPaintWidget<F>
where
    F: Fn(UiRect) -> Vec<PaintCommand> + Send + Sync + 'static,
{
    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        commands.extend((self.paint)(node.content_rect));
    }
}
