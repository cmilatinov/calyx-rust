//! Text in each font, at each anchor, wrapped, cut short and outlined.

use calyx_engine::ui::{
    column, container, row, AlignItems, Anchor, Border, CornerRadius, EdgeInsets, Element,
    PointerEvents, StylePatch, TextOutline, UiColor, UiFont, UiLength,
};

use super::{Page, PageView};
use crate::look::{text, Palette};

const SENTENCE: &str = "Give 3 wheat for 1 stone, or keep every card until your next turn.";

pub struct Text;

impl Page for Text {
    fn title(&self) -> &'static str {
        "Text"
    }

    fn description(&self) -> &'static str {
        "Fonts, wrapping, fitting and outlines."
    }

    fn icon(&self) -> &'static str {
        "text"
    }

    fn build(&self, view: PageView) -> Element {
        // Slides slowly between 140 and 300 points, so the lines break anew.
        let width = 220.0 + 80.0 * (view.time * 0.4).sin();
        let left = column()
            .gap(20.0)
            .children([fonts(), outlines(), lengths()]);
        let right = column()
            .gap(20.0)
            .children([wrapping(), beside_an_icon(width), anchors()]);
        row()
            .id("text")
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .padding(EdgeInsets::all(28.0))
            .gap(20.0)
            .pointer_events(PointerEvents::None)
            .children([left, right])
    }
}

fn fonts() -> Element {
    let palette = Palette::default();
    let faces = [
        (UiFont::Regular, "Regular"),
        (UiFont::Medium, "Medium"),
        (UiFont::Bold, "Bold"),
        (UiFont::BoldItalic, "Bold italic"),
    ];
    let lines = faces.map(|(font, name)| {
        let sample = format!("{name}: 3 wheat for 1 stone ★");
        text(name, sample, palette.body_text())
            .font_size(18.0)
            .font(font)
    });
    panel("fonts", "Fonts").children(lines)
}

fn outlines() -> Element {
    let palette = Palette::default();
    let colors = [palette.amber, palette.red, palette.blue];
    let numbers = colors.iter().enumerate().map(|(index, &color)| {
        let style = palette
            .title_text()
            .font_size(34.0)
            .font(UiFont::BoldItalic)
            .text_color(color)
            .text_outline(TextOutline::solid(UiColor::WHITE, 1.0 + index as f32));
        text(format!("outline-{index}"), "-142!", style)
    });
    // The outlines lie outside the text, and the panel clips.
    let numbers = row()
        .gap(24.0)
        .padding(EdgeInsets::all(4.0))
        .children(numbers);
    panel("outlines", "Outlines").child(numbers)
}

fn lengths() -> Element {
    let cut = boxed("cut", SENTENCE, StylePatch::default());
    let cut = cut.max_width(UiLength::Px(260.0));
    panel("cut-panel", "At most 260 points wide, without wrapping").child(cut)
}

fn wrapping() -> Element {
    let sides = [
        (Anchor::TopLeft, "wrapped-left"),
        (Anchor::TopCenter, "wrapped-center"),
        (Anchor::TopRight, "wrapped-right"),
    ];
    let texts = sides.map(|(anchor, id)| {
        let style = StylePatch::default().text_wrap(true).text_anchor(anchor);
        boxed(id, SENTENCE, style).max_width(UiLength::Px(180.0))
    });
    panel(
        "wrapping",
        "Wrapped at 180 points, aligned left, center and right",
    )
    .child(row().gap(12.0).children(texts))
}

/// A panel of a changing width. The text wraps in what the icon leaves, and
/// the panel's height follows.
fn beside_an_icon(width: f32) -> Element {
    let palette = Palette::default();
    let icon = container()
        .width(UiLength::Px(36.0))
        .height(UiLength::Px(36.0))
        .flex_shrink(0.0)
        .radius(CornerRadius::all(18.0))
        .background(palette.green);
    let message = text("message", SENTENCE, palette.body_text()).text_wrap(true);
    let card = row()
        .id("card")
        .tab_stop(false)
        .max_width(UiLength::Px(width))
        .gap(12.0)
        .padding(EdgeInsets::all(10.0))
        .border(Border::solid(palette.line, 1.0))
        .align_items(AlignItems::Center)
        .children([icon, message]);
    panel("beside", "Wrapped beside an icon, in a changing width")
        .width(UiLength::Px(340.0))
        .child(card)
}

fn anchors() -> Element {
    let anchors = [
        Anchor::TopLeft,
        Anchor::TopCenter,
        Anchor::TopRight,
        Anchor::CenterLeft,
        Anchor::Center,
        Anchor::CenterRight,
        Anchor::BottomLeft,
        Anchor::BottomCenter,
        Anchor::BottomRight,
    ];
    let boxes: Vec<_> = anchors
        .into_iter()
        .map(|anchor| {
            let name = format!("{anchor:?}");
            let style = StylePatch::default().text_anchor(anchor);
            boxed(&name, &name, style)
                .width(UiLength::Px(130.0))
                .height(UiLength::Px(56.0))
        })
        .collect();
    let mut boxes = boxes.into_iter();
    let mut line = || row().gap(12.0).children(boxes.by_ref().take(3));
    panel("anchors", "Anchors in a box of 130 by 56 points").children([line(), line(), line()])
}

/// Text with a border around its box.
fn boxed(id: &str, value: &str, style: StylePatch) -> Element {
    let palette = Palette::default();
    text(id, value, palette.body_text())
        .style(style)
        .padding(EdgeInsets::all(6.0))
        .border(Border::solid(palette.line, 1.0))
}

fn panel(id: &str, title: &str) -> Element {
    let palette = Palette::default();
    let title = text(format!("{id}-title"), title, palette.label_text());
    column()
        .id(id)
        .tab_stop(false)
        .style(palette.panel_style())
        .child(title)
}
