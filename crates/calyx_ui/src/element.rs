use super::cursor::UiCursor;
use super::drag_drop::DragDropOptions;
use super::events::PointerEventKind;
use super::geometry::UiRect;
use super::layout::{GridColumns, LayoutNode};
use super::motion::ElementMotion;
use super::paint::PaintCommand;
use super::style::{PointerEvents, StylePatch, UiColor, UiLength};
use super::theme::{TextStyle, Theme, WidgetKind, WidgetLook};
use super::widgets::{
    CenterWidget, ColumnWidget, ContainerWidget, CustomPaintWidget, ElementId, GridWidget,
    ImageWidget, ProgressBarWidget, RowWidget, SizedBoxWidget, SpacerWidget, StackWidget,
    TextWidget, UiWidget, WrappingRowWidget,
};

/// One element of a HUD: a widget, its styles and the elements inside it.
///
/// A HUD is a tree of these values. Functions such as [`row`] and [`text`] make
/// one, and its methods return it changed. Every style field has a method of
/// its own name.
///
/// ```ignore
/// row().gap(8.0).children([text("Ready?"), button("Start").id("start")])
/// ```
pub struct Element {
    pub(super) id: Option<ElementId>,
    pub(super) widget: Box<dyn UiWidget>,
    pub(super) kind: WidgetKind,
    /// The look of this element alone, in place of the theme's for its kind.
    pub(super) look: Option<WidgetLook>,
    pub(super) selected: bool,
    pub(super) disabled: bool,
    /// The cursor the game set, in place of the one of its widget.
    pub(super) cursor: Option<UiCursor>,
    /// The theme of this element and those inside it, when it is the layer of
    /// a HUD component. A layer covers the view.
    pub(super) theme: Option<Box<Theme>>,
    pub(super) style: StylePatch,
    // Boxed, as few elements have them and every builder call moves the element.
    pub(super) hover_style: Option<Box<StylePatch>>,
    pub(super) pressed_style: Option<Box<StylePatch>>,
    pub(super) focus_style: Option<Box<StylePatch>>,
    pub(super) tab_stop: bool,
    pub(super) stops_down: Vec<PointerEventKind>,
    pub(super) stops_up: Vec<PointerEventKind>,
    pub(super) children: Vec<Element>,
    /// The children that are dialogs or popovers, which take no space in this
    /// element.
    pub(super) dialogs: Vec<Element>,
    pub(super) tooltip: Option<Box<Element>>,
    /// Its animations. They need an id, as the runtime follows it by that.
    pub(super) motion: Option<Box<ElementMotion>>,
    pub(super) drag_drop: Option<Box<DragDropOptions>>,
}

impl Element {
    /// An element that lays out and paints as `widget` does, such as a game's
    /// own [`UiWidget`].
    pub fn new(widget: impl UiWidget) -> Self {
        Self {
            id: None,
            widget: Box::new(widget),
            kind: WidgetKind::Plain,
            look: None,
            selected: false,
            disabled: false,
            cursor: None,
            theme: None,
            style: StylePatch::default(),
            hover_style: None,
            pressed_style: None,
            focus_style: None,
            tab_stop: true,
            stops_down: Vec::new(),
            stops_up: Vec::new(),
            children: Vec::new(),
            dialogs: Vec::new(),
            tooltip: None,
            motion: None,
            drag_drop: None,
        }
    }

    pub(super) fn kind(mut self, kind: WidgetKind) -> Self {
        self.kind = kind;
        self
    }

    /// The whole HUD of a component, in the component's `theme`.
    pub fn layer(self, theme: &Theme) -> Self {
        let mut layer = stack()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .pointer_events(PointerEvents::None)
            .child(self);
        layer.theme = Some(Box::new(*theme));
        layer
    }

    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    #[inline]
    pub fn child(mut self, child: Element) -> Self {
        self.add(child);
        self
    }

    /// Adds `children` after those the element has. An `Option` adds its
    /// element only when it holds one.
    pub fn children(mut self, children: impl IntoIterator<Item = Element>) -> Self {
        for child in children {
            self.add(child);
        }
        self
    }

    fn add(&mut self, child: Element) {
        if child.widget.dialog().is_some() || child.widget.popover().is_some() {
            self.dialogs.push(child);
        } else {
            self.children.push(child);
        }
    }

    /// Shows `content` beside the element after the pointer rested on it for a
    /// moment, and while it visibly holds keyboard focus. The element needs an
    /// id. The tooltip has the theme's `tooltip` look, lies in front of the whole
    /// HUD, stays inside the view and takes no input. A disabled element shows
    /// its tooltip too, to say why.
    ///
    /// ```ignore
    /// button("Build").id("build").tooltip(column().children([
    ///     text("Road"),
    ///     text("1 wood, 1 brick").text_style(theme.text.caption),
    /// ]))
    /// ```
    pub fn tooltip(mut self, mut content: Element) -> Self {
        let mut tooltip = container().kind(WidgetKind::Tooltip);
        // The panel moves along with the content.
        tooltip.motion = content.motion.take();
        if let Some(id) = content.id.as_ref().filter(|_| tooltip.motion.is_some()) {
            tooltip.id = Some(format!("{}-tooltip", id.as_str()).into());
        }
        self.tooltip = Some(Box::new(tooltip.child(content)));
        self
    }

    /// Takes over every style field `patch` sets.
    #[inline]
    pub fn style(mut self, patch: StylePatch) -> Self {
        self.style.merge_from(patch);
        self
    }

    /// Sets the font, the size and the color of the element's text.
    pub fn text_style(self, style: TextStyle) -> Self {
        self.font(style.font)
            .font_size(style.size)
            .text_color(style.color)
    }

    /// Colors the element by its state, in place of the theme's look for it. A
    /// background, text color or border set on the element itself wins over the
    /// look in every state.
    ///
    /// ```ignore
    /// button("Play").look(ui.theme().buttons.primary)
    /// ```
    pub fn look(mut self, look: WidgetLook) -> Self {
        self.look = Some(look);
        self
    }

    /// Whether the element is chosen, such as the open tab or an option that is
    /// on. It then has its selected look.
    pub fn selected(mut self, value: bool) -> Self {
        self.selected = value;
        self
    }

    /// Whether the player cannot use the element now. It then has its disabled
    /// look and takes no press, click or focus. It keeps them from what is
    /// behind it.
    pub fn disabled(mut self, value: bool) -> Self {
        self.disabled = value;
        self
    }

    /// The mouse cursor over the element, in place of the one its widget has: a
    /// hand for a button, a list row, a checkbox, a radio button and a slider,
    /// a text cursor for a text field and arrows to the sides for a number field. The
    /// element needs an id.
    ///
    /// The innermost element under the pointer that has a cursor decides. An
    /// element that holds the pointer keeps its cursor until the button comes up.
    /// A [disabled](Self::disabled) element has only a cursor set here.
    ///
    /// ```ignore
    /// image("card").id("card").cursor(UiCursor::Grab)
    /// ```
    pub fn cursor(mut self, cursor: UiCursor) -> Self {
        self.cursor = Some(cursor);
        self
    }

    #[inline]
    pub fn hover_style(mut self, patch: StylePatch) -> Self {
        self.hover_style = Some(Box::new(patch));
        self
    }

    #[inline]
    pub fn pressed_style(mut self, patch: StylePatch) -> Self {
        self.pressed_style = Some(Box::new(patch));
        self
    }

    /// Styles the element while it visibly holds keyboard focus, in place of
    /// the default focus ring.
    pub fn focus_style(mut self, patch: StylePatch) -> Self {
        self.focus_style = Some(Box::new(patch));
        self
    }

    /// Whether Tab stops at the element. Every element that takes clicks is a
    /// tab stop unless this says otherwise; game code can focus it either way.
    pub fn tab_stop(mut self, value: bool) -> Self {
        self.tab_stop = value;
        self
    }

    /// Keeps `event` from the elements inside this one: on its way down it
    /// reaches this element in the capture phase and ends there.
    pub fn stop_going_down(mut self, event: PointerEventKind) -> Self {
        self.stops_down.push(event);
        self
    }

    /// Keeps `event` from going back up to the elements around this one,
    /// whether it started on this element or on one inside it. They still see
    /// it in the capture phase, on its way down.
    pub fn stop_going_up(mut self, event: PointerEventKind) -> Self {
        self.stops_up.push(event);
        self
    }

    /// Whether one of the element's styles or its look in `theme` gives it a
    /// transition.
    pub(super) fn has_transition(&self, theme: &Theme) -> bool {
        let state_styles = [&self.hover_style, &self.pressed_style, &self.focus_style];
        let states = state_styles.into_iter().flatten().map(Box::as_ref);
        let mut styles = states.chain([&self.style]);
        let look = self.look_in(theme);
        look.is_some_and(|look| look.transition.duration > 0.0)
            || styles.any(|style| style.transition.is_some())
    }

    /// The element's own look, or else the one `theme` has for its kind.
    pub(super) fn look_in<'a>(&'a self, theme: &'a Theme) -> Option<&'a WidgetLook> {
        self.look.as_ref().or_else(|| theme.default_look(self.kind))
    }

    /// The first element with id `id` in this tree.
    pub(super) fn find(&self, id: &ElementId) -> Option<&Element> {
        if self.id.as_ref() == Some(id) {
            return Some(self);
        }
        self.children_and_dialogs().find_map(|child| child.find(id))
    }

    /// The dialogs and popovers of this element that `node`, its node, shows. A
    /// submenu can be in the tree and closed.
    pub(super) fn shown_dialogs<'a>(
        &'a self,
        node: &'a LayoutNode,
    ) -> impl Iterator<Item = (&'a Element, &'a LayoutNode)> {
        node.dialogs.iter().filter_map(|shown| {
            let mut dialogs = self.dialogs.iter();
            Some((dialogs.find(|dialog| dialog.id == shown.id)?, shown))
        })
    }

    /// The theme of the element `id` in this tree, which has `theme` around it.
    pub(super) fn theme_of<'a>(&'a self, id: &ElementId, theme: &'a Theme) -> Option<&'a Theme> {
        let theme = self.theme.as_deref().unwrap_or(theme);
        if self.id.as_ref() == Some(id) {
            return Some(theme);
        }
        let mut inside = self.children_and_dialogs();
        inside.find_map(|child| child.theme_of(id, theme))
    }

    pub(super) fn children_and_dialogs(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().chain(&self.dialogs)
    }
}

/// Fits its children, which lie over each other.
pub fn container() -> Element {
    Element::new(ContainerWidget)
}

/// Children side by side. It fits them unless it has a size.
pub fn row() -> Element {
    Element::new(RowWidget)
}

/// Children under each other. It fits them unless it has a size.
pub fn column() -> Element {
    Element::new(ColumnWidget)
}

/// A [`column`] with the fill, border, corners, padding and gap the theme has
/// for panels.
///
/// ```ignore
/// panel().children([text("Settings").text_style(theme.text.title), options])
/// ```
pub fn panel() -> Element {
    column().kind(WidgetKind::Panel)
}

/// Children side by side, on a new line when one is full, with `gap` between
/// them and `line_gap` between lines. A child wider than the row gets a line of
/// its own and shrinks as in a [`row`]. A child that fills takes what the others
/// leave of its line.
pub fn wrapping_row() -> Element {
    Element::new(WrappingRowWidget)
}

/// Children in columns of these widths, row after row, with `gap` between the
/// columns and `line_gap` between the rows. `Px` and `Percent` columns are
/// fixed, an `Auto` column fits its widest cell, and `Fill` columns share what
/// is left. A row fits its highest cell. A child lies in its cell as in a
/// [`stack`].
///
/// ```ignore
/// // A place, a name and right-aligned points for each player.
/// grid([UiLength::Px(24.0), UiLength::Fill, UiLength::Auto])
///     .width(UiLength::Fill)
///     .gap(12.0)
///     .children(players.iter().flat_map(|player| [
///         text(&player.place),
///         text(&player.name),
///         text(&player.points).anchor(Anchor::TopRight),
///     ]))
/// ```
pub fn grid(columns: impl IntoIterator<Item = UiLength>) -> Element {
    let mut widths: Vec<_> = columns.into_iter().collect();
    if widths.is_empty() {
        widths.push(UiLength::Auto);
    }
    Element::new(GridWidget {
        columns: GridColumns::Widths(widths),
    })
}

/// A [`grid`] of as many equal columns as fit at `min_width` points or more, but
/// no more than it has children. One column stays when even that does not fit.
///
/// ```ignore
/// // Three cards side by side in a wide view, under each other in a narrow one.
/// auto_grid(280.0).width(UiLength::Fill).gap(16.0).line_gap(16.0).children(cards)
/// ```
pub fn auto_grid(min_width: f32) -> Element {
    Element::new(GridWidget {
        columns: GridColumns::AtLeast(min_width.max(0.0)),
    })
}

/// Children over each other, the last in front. It fits the largest unless it
/// has a size. Each lies at its `anchor`, moved right and down by its `offset`,
/// which the size of the stack leaves out.
///
/// ```ignore
/// stack().width(UiLength::Fill).height(UiLength::Fill).children([
///     minimap.anchor(Anchor::BottomRight).offset(UiPoint::new(-16.0, -16.0)),
///     clock.anchor(Anchor::TopCenter).offset(UiPoint::new(0.0, 12.0)),
/// ])
/// ```
pub fn stack() -> Element {
    Element::new(StackWidget)
}

/// `child` in the middle of the element. Give it a size, such as `Fill`, as it
/// otherwise fits the child.
pub fn center(child: Element) -> Element {
    Element::new(CenterWidget).child(child)
}

/// Text in the element's `font`, `font_size`, `text_color` and `text_outline`. `text_anchor`
/// says where in the element it sits. Text wider than the element is cut to one line with an
/// ellipsis, and with `text_wrap(true)` it wraps.
///
/// ```ignore
/// text(description).max_width(UiLength::Px(240.0)).text_wrap(true)
/// ```
pub fn text(value: impl Into<String>) -> Element {
    Element::new(TextWidget { text: value.into() })
}

/// The texture asset `texture` names; see `SceneHud`. The text color
/// tints it, and is white unless the element sets it.
pub fn image(texture: impl Into<String>) -> Element {
    Element::new(ImageWidget {
        texture: texture.into(),
    })
    .text_color(UiColor::WHITE)
}

pub fn progress_bar(value: f32, fill: UiColor) -> Element {
    Element::new(ProgressBarWidget {
        value: value.clamp(0.0, 1.0),
        fill,
    })
}

/// Takes the space its row or column has left.
pub fn spacer() -> Element {
    Element::new(SpacerWidget)
        .flex_grow(1.0)
        .width(UiLength::Fill)
        .height(UiLength::Fill)
}

pub fn sized_box() -> Element {
    Element::new(SizedBoxWidget)
}

/// Paints the commands `paint` returns for the rectangle the element was given,
/// inside its padding. The positions in the commands are the view's, so they
/// start from that rectangle. It has no content to fit, so give it a size.
///
/// ```ignore
/// custom_paint(|rect| vec![PaintCommand::Line {
///     start: rect.min,
///     end: rect.max,
///     color: UiColor::WHITE,
///     width: 1.0,
/// }])
/// .width(UiLength::Fill)
/// .height(UiLength::Px(40.0))
/// ```
pub fn custom_paint(
    paint: impl Fn(UiRect) -> Vec<PaintCommand> + Send + Sync + 'static,
) -> Element {
    Element::new(CustomPaintWidget { paint })
}
