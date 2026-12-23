use super::geometry::{UiPoint, UiSize};
use super::layout::LayoutNode;
use super::paint::PaintCommand;
use super::style::{Border, Style, UiColor};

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
    /// The column of a [`ScrollArea`](super::scroll_area::ScrollArea).
    Scroll,
}

/// How an [`Element`](super::Element) lays out and paints. A game implements it for a widget of\n/// its own and builds it with [`Element::new`](super::Element::new).
pub trait UiWidget: Send + Sync + 'static {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::Leaf
    }

    fn default_size(&self, style: &Style, max: UiSize) -> UiSize;

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>);

    /// The border drawn round the node, outside its clip.
    fn border(&self, node: &LayoutNode) -> Border {
        node.style.border
    }

    /// The text field this widget is, when it is one. The runtime edits a
    /// focused text field with the keyboard.
    fn text_field(&self) -> Option<&super::text_field::TextFieldWidget> {
        None
    }

    /// The scroll area this widget is, when it is one. Its layout kind is
    /// [`UiLayoutKind::Scroll`].
    fn scroll_area(&self) -> Option<&super::scroll_area::ScrollAreaWidget> {
        None
    }
}

pub struct ContainerWidget;
pub struct RowWidget;
pub struct ColumnWidget;
pub struct StackWidget;
pub struct CenterWidget;
pub struct SpacerWidget;
pub struct SizedBoxWidget;

pub struct TextWidget {
    pub text: String,
}

pub struct ImageWidget {
    pub texture: String,
}

pub struct ButtonWidget {
    pub label: String,
}

pub struct ProgressBarWidget {
    pub value: f32,
    pub fill: UiColor,
}

pub struct CustomPaintWidget {
    pub commands: Vec<PaintCommand>,
}

impl UiWidget for ContainerWidget {
    fn default_size(&self, _style: &Style, max: UiSize) -> UiSize {
        max
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

impl UiWidget for RowWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::Row
    }

    fn default_size(&self, _style: &Style, max: UiSize) -> UiSize {
        max
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

impl UiWidget for ColumnWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::Column
    }

    fn default_size(&self, _style: &Style, max: UiSize) -> UiSize {
        max
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

impl UiWidget for StackWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::Stack
    }

    fn default_size(&self, _style: &Style, max: UiSize) -> UiSize {
        max
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

impl UiWidget for CenterWidget {
    fn layout_kind(&self) -> UiLayoutKind {
        UiLayoutKind::Center
    }

    fn default_size(&self, _style: &Style, max: UiSize) -> UiSize {
        max
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

impl UiWidget for SpacerWidget {
    fn default_size(&self, _style: &Style, _max: UiSize) -> UiSize {
        UiSize::ZERO
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

impl UiWidget for SizedBoxWidget {
    fn default_size(&self, _style: &Style, _max: UiSize) -> UiSize {
        UiSize::ZERO
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

impl UiWidget for TextWidget {
    fn default_size(&self, style: &Style, _max: UiSize) -> UiSize {
        UiSize::new(
            self.text.len() as f32 * style.font_size * 0.5,
            style.font_size * 1.25,
        )
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        commands.push(PaintCommand::Text {
            rect: node.content_rect,
            text: self.text.clone(),
            color: node.style.text_color.with_alpha(node.style.opacity),
            font_size: node.style.font_size,
        });
    }
}

impl UiWidget for ButtonWidget {
    fn default_size(&self, style: &Style, _max: UiSize) -> UiSize {
        UiSize::new(
            self.label.len() as f32 * style.font_size * 0.55 + style.padding.horizontal(),
            style.font_size * 1.4 + style.padding.vertical(),
        )
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        commands.push(PaintCommand::Text {
            rect: node.content_rect,
            text: self.label.clone(),
            color: node.style.text_color.with_alpha(node.style.opacity),
            font_size: node.style.font_size,
        });
    }
}

impl UiWidget for ImageWidget {
    fn default_size(&self, _style: &Style, _max: UiSize) -> UiSize {
        UiSize::ZERO
    }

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
    fn default_size(&self, _style: &Style, max: UiSize) -> UiSize {
        UiSize::new(160.0_f32.min(max.width), 16.0_f32.min(max.height))
    }

    fn paint(&self, node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        let fill_rect = super::geometry::UiRect {
            max: UiPoint::new(
                node.content_rect.min.x + node.content_rect.width() * self.value.clamp(0.0, 1.0),
                node.content_rect.max.y,
            ),
            ..node.content_rect
        };
        commands.push(PaintCommand::FillRect {
            rect: fill_rect,
            color: self.fill.with_alpha(node.style.opacity),
            radius: node.style.radius,
        });
    }
}

impl UiWidget for CustomPaintWidget {
    fn default_size(&self, _style: &Style, _max: UiSize) -> UiSize {
        UiSize::ZERO
    }

    fn paint(&self, _node: &LayoutNode, commands: &mut Vec<PaintCommand>) {
        commands.extend(self.commands.iter().cloned());
    }
}
