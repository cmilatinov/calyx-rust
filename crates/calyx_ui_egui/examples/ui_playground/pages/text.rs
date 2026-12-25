//! Text in each font, wrapped, cut short, made to fit, outlined and at each
//! anchor.

use calyx_ui::{
    auto_grid, column, container, fitted_text, grid, row, text, AlignItems, Anchor, Element,
    TextOutline, Theme, UiFont, UiLength,
};

use super::{Page, PageView};
use crate::design::{caption, icon, readable_part, tile};

const SENTENCE: &str = "Give 3 wheat for 1 stone, or keep every card until your next turn.";
const NAME: &str = "Bartholomew the Magnificent";
const ANCHORS: [(Anchor, &str); 9] = [
    (Anchor::TopLeft, "Top left"),
    (Anchor::TopCenter, "Top center"),
    (Anchor::TopRight, "Top right"),
    (Anchor::CenterLeft, "Center left"),
    (Anchor::Center, "Center"),
    (Anchor::CenterRight, "Center right"),
    (Anchor::BottomLeft, "Bottom left"),
    (Anchor::BottomCenter, "Bottom center"),
    (Anchor::BottomRight, "Bottom right"),
];

pub struct Text;

impl Page for Text {
    fn title(&self) -> &'static str {
        "Text"
    }

    fn description(&self) -> &'static str {
        "Fonts, wrapping, fitting and outlines."
    }

    fn build(&self, view: PageView) -> Element {
        let theme = view.theme;
        // Slides slowly between 180 and 340 units, so the lines break anew.
        let width = 260.0 + 80.0 * (view.time * 0.4).sin();
        let first = vec![
            readable_part(
                theme,
                "Fonts",
                "A character a font lacks comes from another one.",
                fonts(theme),
            ),
            readable_part(
                theme,
                "Outlines",
                "They keep a number readable over a picture.",
                outlines(theme),
            ),
            readable_part(
                theme,
                "Made to fit",
                "The text gets smaller, down to a size of 9. Then it is cut.",
                fitted(theme),
            ),
        ];
        let second = vec![
            readable_part(
                theme,
                "Wrapped",
                "The anchor says which side the lines align to.",
                wrapped(theme),
            ),
            readable_part(
                theme,
                "Wrapped beside an icon",
                "The box changes its width, and its height follows.",
                beside_an_icon(theme, width),
            ),
            readable_part(
                theme,
                "Cut short",
                "Without wrapping, text ends in an ellipsis where its space ends.",
                tile(theme, text(SENTENCE).width(UiLength::Fill)).width(UiLength::Px(260.0)),
            ),
        ];
        let third = vec![readable_part(
            theme,
            "Anchors",
            "Where text sits in a box larger than it.",
            anchors(theme),
        )];
        view.body([view.columns(330.0, [first, second, third])])
    }
}

fn fonts(theme: &Theme) -> Element {
    let faces = [
        (UiFont::Regular, "Regular"),
        (UiFont::Medium, "Medium"),
        (UiFont::Bold, "Bold"),
        (UiFont::BoldItalic, "Bold italic"),
    ];
    let lines = faces.into_iter().flat_map(|(font, name)| {
        [
            caption(theme, name).anchor(Anchor::CenterLeft),
            text("3 wheat for 1 stone \u{2605}")
                .text_style(theme.text.display)
                .font(font),
        ]
    });
    grid([UiLength::Px(72.0), UiLength::Fill])
        .width(UiLength::Fill)
        .gap(theme.spacing.md)
        .line_gap(theme.spacing.sm)
        .children(lines)
}

fn outlines(theme: &Theme) -> Element {
    let colors = theme.colors;
    let numbers = [
        ("-142", colors.destructive.color, 1.0),
        ("+25", colors.primary.color, 2.0),
        ("x3", colors.surface.color, 3.0),
    ];
    row()
        .gap(3.0 * theme.spacing.xl)
        .align_items(AlignItems::Center)
        .children(numbers.map(|(number, color, width)| {
            let (outline, size) = (colors.surface.on, 2.0 * theme.text.display.size);
            text(number)
                .text_style(theme.text.display.colored(color))
                .font(UiFont::BoldItalic)
                .font_size(size)
                .text_outline(TextOutline::solid(outline, width))
        }))
}

fn fitted(theme: &Theme) -> Element {
    let lines = [220.0, 150.0, 110.0, 70.0].into_iter().flat_map(|width| {
        let name = fitted_text(NAME, 9.0)
            .text_style(theme.text.title)
            .width(UiLength::Px(width))
            .background(theme.colors.muted.color);
        let width = caption(theme, format!("{width} wide"));
        [width.anchor(Anchor::CenterLeft), name]
    });
    grid([UiLength::Px(72.0), UiLength::Fill])
        .width(UiLength::Fill)
        .gap(theme.spacing.md)
        .line_gap(theme.spacing.sm)
        .children(lines)
}

fn wrapped(theme: &Theme) -> Element {
    let sides = [Anchor::TopLeft, Anchor::TopCenter, Anchor::TopRight];
    auto_grid(100.0)
        .width(UiLength::Fill)
        .gap(theme.spacing.md)
        .line_gap(theme.spacing.md)
        .children(sides.map(|side| {
            let lines = text(SENTENCE)
                .width(UiLength::Fill)
                .text_wrap(true)
                .text_anchor(side);
            tile(theme, lines).width(UiLength::Fill)
        }))
}

fn beside_an_icon(theme: &Theme, width: f32) -> Element {
    let content = row()
        .width(UiLength::Fill)
        .gap(theme.spacing.lg)
        .align_items(AlignItems::Center)
        .children([
            icon("refresh", 24.0, theme.colors.primary.color).flex_shrink(0.0),
            text(SENTENCE).width(UiLength::Fill).text_wrap(true),
        ]);
    // The height of the narrowest box, so that nothing under it moves.
    container()
        .height(UiLength::Px(104.0))
        .child(tile(theme, content).width(UiLength::Px(width)))
}

fn anchors(theme: &Theme) -> Element {
    let boxes = ANCHORS.map(|(anchor, name)| {
        let name = text(name)
            .width(UiLength::Fill)
            .height(UiLength::Px(64.0))
            .text_anchor(anchor);
        tile(theme, name)
            .padding(calyx_ui::EdgeInsets::all(theme.spacing.sm))
            .width(UiLength::Fill)
    });
    column().width(UiLength::Fill).child(
        grid([UiLength::Fill; 3])
            .width(UiLength::Fill)
            .gap(theme.spacing.md)
            .line_gap(theme.spacing.md)
            .children(boxes),
    )
}
