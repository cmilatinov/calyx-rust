use crate::ui::*;

const VIEW: UiSize = UiSize::new(400.0, 300.0);
const FILL: UiLength = UiLength::Fill;

/// The layout of `root` in a view of 400 by 300 points at the origin.
fn layout(root: &Element) -> LayoutNode {
    layout_in(root, VIEW.width, VIEW.height)
}

fn view() -> UiRect {
    UiRect::from_min_size(UiPoint::ZERO, VIEW)
}

fn layout_in(root: &Element, width: f32, height: f32) -> LayoutNode {
    let view = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(width, height));
    let state = InteractionState::default();
    layout_tree(root, &UiContext::default(), view, &Theme::default(), &state)
}

/// A box of `width` by `height` points.
fn sized(width: f32, height: f32) -> Element {
    sized_box()
        .width(UiLength::Px(width))
        .height(UiLength::Px(height))
}

/// The left, top, width and height of the element at `path`, the index of a
/// child at each level.
fn rect(root: &LayoutNode, path: &[usize]) -> [f32; 4] {
    let node = path.iter().fold(root, |node, &index| &node.children[index]);
    let rect = node.rect;
    [rect.min.x, rect.min.y, rect.width(), rect.height()]
}

#[test]
fn containers_fit_nested_content_with_padding_margins_and_gaps() {
    let root = column()
        .padding(EdgeInsets::all(10.0))
        .gap(5.0)
        .child(sized(30.0, 20.0))
        .child(
            row()
                .padding(EdgeInsets::symmetric(4.0, 2.0))
                .gap(3.0)
                .child(sized(40.0, 10.0).margin(EdgeInsets::all(1.0)))
                .child(stack().child(sized(15.0, 25.0)).child(sized(20.0, 5.0))),
        )
        .child(container().padding(EdgeInsets::all(6.0)));

    let layout = layout(&root);

    assert_eq!(rect(&layout, &[]), [0.0, 0.0, 93.0, 91.0]);
    assert_eq!(rect(&layout, &[1]), [10.0, 35.0, 73.0, 29.0]);
    assert_eq!(rect(&layout, &[1, 0]), [15.0, 38.0, 40.0, 10.0]);
    assert_eq!(rect(&layout, &[1, 1]), [59.0, 37.0, 20.0, 25.0]);
    assert_eq!(rect(&layout, &[2]), [10.0, 69.0, 12.0, 12.0]);
}

#[test]
fn every_kind_of_container_fits_its_content_and_fills_only_when_told_to() {
    let kinds: [fn() -> Element; 5] = [container, row, column, stack, || {
        ScrollArea::new("area").build()
    }];
    let fitting = |element: Element| element.child(sized(30.0, 20.0));
    for (index, kind) in kinds.into_iter().enumerate() {
        let root = layout(&fitting(kind()));
        assert_eq!(rect(&root, &[]), [0.0, 0.0, 30.0, 20.0], "kind {index}");
        let root = layout(&fitting(kind()).width(FILL).height(FILL));
        assert_eq!(rect(&root, &[]), [0.0, 0.0, 400.0, 300.0], "kind {index}");
        for parent in [row(), column(), stack()] {
            let root = layout(&parent.width(FILL).height(FILL).child(fitting(kind())));
            assert_eq!(rect(&root, &[0]), [0.0, 0.0, 30.0, 20.0], "kind {index}");
        }
    }
}

#[test]
fn a_fitting_size_stays_within_the_limits() {
    let panel = || {
        column()
            .padding(EdgeInsets::all(5.0))
            .child(sized(50.0, 20.0))
    };
    let size = |element: Element| {
        let [_, _, width, height] = rect(&layout(&element), &[]);
        (width, height)
    };
    assert_eq!(size(panel()), (60.0, 30.0));
    let wide = panel().min_width(UiLength::Px(80.0));
    assert_eq!(size(wide), (80.0, 30.0));
    let short = panel().max_height(UiLength::Px(25.0));
    assert_eq!(size(short), (60.0, 25.0));
    let half = panel().min_width(UiLength::Percent(0.5));
    assert_eq!(size(half), (200.0, 30.0));
    let filling = panel().width(FILL).max_width(UiLength::Percent(0.25));
    assert_eq!(size(filling), (100.0, 30.0));
    // The limits of a child count in the size of its parent.
    let nested = column().child(panel().min_width(UiLength::Px(90.0)));
    assert_eq!(size(nested), (90.0, 30.0));
    // The view limits every size.
    assert_eq!(size(sized(500.0, 500.0)), (400.0, 300.0));
}

#[test]
fn a_limited_column_shrinks_the_content_of_the_rows_inside_it() {
    let root = column()
        .max_width(UiLength::Px(60.0))
        .child(row().children([sized(80.0, 10.0), sized(40.0, 10.0)]));

    let layout = layout(&root);

    assert_eq!(rect(&layout, &[]), [0.0, 0.0, 60.0, 10.0]);
    assert_eq!(rect(&layout, &[0]), [0.0, 0.0, 60.0, 10.0]);
    assert_eq!(rect(&layout, &[0, 0]), [0.0, 0.0, 40.0, 10.0]);
    assert_eq!(rect(&layout, &[0, 1]), [40.0, 0.0, 20.0, 10.0]);
}

#[test]
fn a_child_that_fills_a_fitting_parent_takes_the_size_of_the_other_content() {
    let header = row()
        .width(FILL)
        .children([sized(20.0, 10.0), spacer(), sized(30.0, 10.0)]);
    let bar = progress_bar(0.5, UiColor::WHITE)
        .width(FILL)
        .height(UiLength::Px(8.0));
    let root = column().children([header, sized(100.0, 5.0), bar]);

    let layout = layout(&root);

    // The bar's own 160 points make the column that wide.
    assert_eq!(rect(&layout, &[]), [0.0, 0.0, 160.0, 23.0]);
    assert_eq!(rect(&layout, &[0]), [0.0, 0.0, 160.0, 10.0]);
    assert_eq!(rect(&layout, &[0, 2]), [130.0, 0.0, 30.0, 10.0]);
    assert_eq!(rect(&layout, &[2]), [0.0, 15.0, 160.0, 8.0]);
}

#[test]
fn stretching_is_the_parent_s_choice() {
    let menu = |align| {
        let root = column()
            .align_items(align)
            .children([row().child(sized(30.0, 10.0)), sized(50.0, 10.0)]);
        rect(&layout(&root), &[0])
    };
    assert_eq!(menu(AlignItems::Start), [0.0, 0.0, 30.0, 10.0]);
    assert_eq!(menu(AlignItems::Center), [10.0, 0.0, 30.0, 10.0]);
    assert_eq!(menu(AlignItems::End), [20.0, 0.0, 30.0, 10.0]);
    assert_eq!(menu(AlignItems::Stretch), [0.0, 0.0, 50.0, 10.0]);
}

#[test]
fn children_with_limits_leave_the_rest_to_the_others() {
    let fill = || sized_box().width(FILL).height(UiLength::Px(10.0));
    let widths = |children: Vec<Element>| {
        let root = row().width(UiLength::Px(200.0)).children(children);
        let layout = layout(&root);
        let widths = layout.children.iter().map(|child| child.rect.width());
        widths.collect::<Vec<_>>()
    };
    assert_eq!(widths(vec![fill(), fill()]), [100.0, 100.0]);
    let small = || fill().max_width(UiLength::Px(20.0));
    assert_eq!(widths(vec![small(), fill(), fill()]), [20.0, 90.0, 90.0]);
    let large = || fill().min_width(UiLength::Px(150.0));
    assert_eq!(widths(vec![large(), fill(), fill()]), [150.0, 25.0, 25.0]);
    // Too little space: the first gives up all it may, the second the rest.
    let first = sized(150.0, 10.0).min_width(UiLength::Px(120.0));
    assert_eq!(widths(vec![first, sized(150.0, 10.0)]), [120.0, 80.0]);
}

#[test]
fn a_percentage_in_a_row_is_of_the_row() {
    let half = sized_box()
        .width(UiLength::Percent(0.5))
        .height(UiLength::Px(10.0));
    let root = row()
        .width(UiLength::Px(200.0))
        .children([half, sized(20.0, 10.0)]);

    let layout = layout(&root);

    assert_eq!(rect(&layout, &[0]), [0.0, 0.0, 100.0, 10.0]);
    assert_eq!(rect(&layout, &[1]), [100.0, 0.0, 20.0, 10.0]);
}

#[test]
fn a_scroll_area_takes_what_a_limited_panel_leaves_and_fits_short_content() {
    let panel = |lines: usize| {
        let area = ScrollArea::new("area")
            .build()
            .height(FILL)
            .children((0..lines).map(|_| row().child(sized(50.0, 20.0))));
        column()
            .gap(4.0)
            .max_height(UiLength::Px(100.0))
            .children([sized(30.0, 16.0), area])
    };

    let short = layout(&panel(2));
    assert_eq!(rect(&short, &[]), [0.0, 0.0, 50.0, 60.0]);
    assert_eq!(rect(&short, &[1]), [0.0, 20.0, 50.0, 40.0]);
    assert_eq!(short.children[1].scroll.as_ref().unwrap().max_offset(), 0.0);

    let long = layout(&panel(10));
    assert_eq!(rect(&long, &[]), [0.0, 0.0, 50.0, 100.0]);
    assert_eq!(rect(&long, &[0]), [0.0, 0.0, 30.0, 16.0]);
    assert_eq!(rect(&long, &[1]), [0.0, 20.0, 50.0, 80.0]);
    assert_eq!(rect(&long, &[1, 9]), [0.0, 200.0, 50.0, 20.0]);
    assert_eq!(
        long.children[1].scroll.as_ref().unwrap().max_offset(),
        120.0
    );
}

#[test]
fn center_places_its_child_in_the_middle_of_its_own_size() {
    let child = || {
        sized(40.0, 20.0).margin(EdgeInsets {
            left: 10.0,
            ..EdgeInsets::ZERO
        })
    };
    let filling = layout(&center(child()).width(FILL).height(FILL));
    assert_eq!(rect(&filling, &[0]), [185.0, 140.0, 40.0, 20.0]);
    let fitting = layout(&center(child()));
    assert_eq!(rect(&fitting, &[]), [0.0, 0.0, 50.0, 20.0]);
    assert_eq!(rect(&fitting, &[0]), [10.0, 0.0, 40.0, 20.0]);
}

#[test]
fn custom_painting_gets_the_rectangle_of_its_element() {
    let fill = |rect| PaintCommand::FillRect {
        rect,
        color: UiColor::WHITE,
        radius: CornerRadius::none(),
    };
    let map = custom_paint(move |rect| vec![fill(rect)])
        .padding(EdgeInsets::all(5.0))
        .width(FILL)
        .height(UiLength::Px(40.0));
    let root = column()
        .width(UiLength::Px(120.0))
        .padding(EdgeInsets::all(10.0))
        .children([sized(20.0, 30.0), map]);

    let commands = collect_paint_commands(&root, &layout(&root), view());

    let inside = UiRect::from_min_size(UiPoint::new(15.0, 45.0), UiSize::new(90.0, 30.0));
    assert_eq!(commands, [fill(inside)]);
}

const PARAGRAPH: &str = "Give 3 wheat for 1 stone, or keep every card until the next turn.";

/// The size of the wrapped [`PARAGRAPH`] in a box `width` wide.
fn paragraph_size(width: f32) -> UiSize {
    UiContext::default().measure_wrapped_text(UiFont::Bold, 16.0, PARAGRAPH, width)
}

fn paragraph() -> Element {
    text(PARAGRAPH).font(UiFont::Bold).text_wrap(true)
}

#[test]
fn a_container_fits_the_lines_of_wrapped_text() {
    let one_line = UiContext::default().measure_text(UiFont::Bold, 16.0, PARAGRAPH);
    let size = paragraph_size(160.0);
    assert!(size.width <= 160.0);
    assert!(size.height >= one_line.height * 3.0);
    let root = column()
        .max_width(UiLength::Px(180.0))
        .padding(EdgeInsets::all(10.0))
        .children([paragraph(), sized(20.0, 5.0)]);

    let layout = layout(&root);

    assert_eq!(rect(&layout, &[0]), [10.0, 10.0, size.width, size.height]);
    assert_eq!(rect(&layout, &[1])[1], 10.0 + size.height);
    let (width, height) = (size.width + 20.0, size.height + 25.0);
    assert_eq!(rect(&layout, &[]), [0.0, 0.0, width, height]);
}

#[test]
fn wrapped_text_beside_others_makes_its_row_and_panel_taller() {
    let narrow = paragraph_size(160.0);
    assert!(narrow.height > paragraph_size(260.0).height);
    let icon = || sized(100.0, 20.0).flex_shrink(0.0);
    let root = column()
        .max_width(UiLength::Px(260.0))
        .children([row().children([icon(), paragraph()]), sized(20.0, 5.0)]);

    let layout = layout(&root);

    let [left, top, width, height] = rect(&layout, &[0, 1]);
    assert_eq!([left, top, height], [100.0, 0.0, narrow.height]);
    assert!((width - 160.0).abs() < 0.01, "{width}");
    assert_eq!(rect(&layout, &[0])[3], narrow.height);
    assert_eq!(rect(&layout, &[1])[1], narrow.height);
    assert_eq!(rect(&layout, &[])[3], narrow.height + 5.0);
}

#[test]
fn wrapped_text_that_gets_a_part_of_a_fitting_parent_fits_its_lines() {
    // The part is of the view while measuring, and of the panel in the end.
    let half = paragraph().width(UiLength::Percent(0.5));
    let root = stack().child(column().children([sized(300.0, 5.0), half]));

    let layout = layout(&root);

    let size = paragraph_size(150.0);
    assert!(size.height > paragraph_size(200.0).height);
    assert_eq!(rect(&layout, &[0, 1]), [0.0, 5.0, 150.0, size.height]);
    assert_eq!(rect(&layout, &[0])[3], 5.0 + size.height);
}

#[test]
fn text_that_does_not_wrap_keeps_one_line_in_a_narrow_box() {
    let line = UiContext::default().measure_text(UiFont::Bold, 16.0, PARAGRAPH);
    let root = text(PARAGRAPH).max_width(UiLength::Px(100.0));
    assert_eq!(rect(&layout(&root), &[]), [0.0, 0.0, 100.0, line.height]);
}

#[test]
fn wrapped_text_fits_the_column_of_its_grid() {
    let narrow = paragraph_size(160.0);
    assert!(narrow.height > paragraph_size(400.0).height);
    let columns = [[UiLength::Px(160.0), FILL], [FILL, UiLength::Px(240.0)]];
    for columns in columns {
        let root = grid(columns).width(FILL).line_gap(5.0).children([
            paragraph(),
            sized(20.0, 10.0),
            sized(10.0, 10.0),
        ]);
        let rects = child_rects(&root, 400.0, 600.0);
        assert_eq!(rects[0], [0.0, 0.0, 160.0, narrow.height]);
        assert_eq!(rects[2][1], narrow.height + 5.0);
    }

    let cards = auto_grid(150.0)
        .width(FILL)
        .children([paragraph(), paragraph()]);
    let panel = layout_in(&column().child(cards), 320.0, 600.0);
    assert_eq!(rect(&panel, &[0, 1])[0], 160.0);
    assert_eq!(rect(&panel, &[])[3], narrow.height);
}

#[test]
fn wrapped_text_in_a_wrapping_row_fits_the_width_siblings_leave() {
    let narrow = paragraph_size(160.0);
    assert!(narrow.height > paragraph_size(260.0).height);
    let lines = wrapping_row().children([sized(20.0, 5.0), paragraph(), sized(150.0, 5.0)]);
    let root = row().children([sized(100.0, 20.0).flex_shrink(0.0), lines]);

    let layout = layout_in(&root, 260.0, 600.0);

    let [left, top, width, height] = rect(&layout, &[1, 1]);
    assert_eq!([left, top, height], [100.0, 5.0, narrow.height]);
    assert!((width - 160.0).abs() < 0.01, "{width}");
    assert_eq!(rect(&layout, &[1, 2])[1], 5.0 + narrow.height);
    assert_eq!(rect(&layout, &[])[3], narrow.height + 10.0);
}

#[test]
fn anchored_wrapped_text_ends_at_its_anchor() {
    // The half is of the view while measuring, and of the stack in the end.
    let half = paragraph()
        .width(UiLength::Percent(0.5))
        .anchor(Anchor::BottomRight);
    let stack = stack().children([sized(320.0, 300.0), half]);
    let layout = layout_in(&column().child(stack), 640.0, 600.0);
    let height = paragraph_size(160.0).height;
    assert_eq!(
        rect(&layout, &[0, 1]),
        [160.0, 300.0 - height, 160.0, height]
    );
}

/// The rectangles of the children of `root` in a view of `width` by `height`.
fn child_rects(root: &Element, width: f32, height: f32) -> Vec<[f32; 4]> {
    let layout = layout_in(root, width, height);
    (0..layout.children.len())
        .map(|index| rect(&layout, &[index]))
        .collect()
}

#[test]
fn a_stack_places_its_children_by_anchor_and_offset_at_any_view_size() {
    use Anchor::*;
    let anchors = [
        (TopLeft, 0.0, 0.0),
        (TopCenter, 0.5, 0.0),
        (TopRight, 1.0, 0.0),
        (CenterLeft, 0.0, 0.5),
        (Center, 0.5, 0.5),
        (CenterRight, 1.0, 0.5),
        (BottomLeft, 0.0, 1.0),
        (BottomCenter, 0.5, 1.0),
        (BottomRight, 1.0, 1.0),
    ];
    let offset = UiPoint::new(-3.0, 7.0);
    let root = stack()
        .width(FILL)
        .height(FILL)
        .padding(EdgeInsets::all(10.0))
        .children(anchors.map(|(anchor, ..)| sized(40.0, 20.0).anchor(anchor).offset(offset)));
    for (width, height) in [(400.0, 300.0), (1920.0, 1080.0), (100.0, 80.0)] {
        let expected = anchors.map(|(_, x, y)| {
            [
                10.0 + (width - 60.0) * x - 3.0,
                10.0 + (height - 40.0) * y + 7.0,
                40.0,
                20.0,
            ]
        });
        assert_eq!(child_rects(&root, width, height), expected);
    }
}

#[test]
fn an_anchored_child_keeps_its_margin_and_is_no_larger_than_its_stack() {
    let child = sized(80.0, 50.0)
        .margin(EdgeInsets::all(5.0))
        .anchor(Anchor::BottomRight);
    let root = stack().width(FILL).height(FILL).child(child);
    assert_eq!(
        child_rects(&root, 200.0, 100.0),
        [[115.0, 45.0, 80.0, 50.0]]
    );
    assert_eq!(child_rects(&root, 60.0, 40.0), [[5.0, 5.0, 50.0, 30.0]]);
}

#[test]
fn an_offset_moves_a_child_out_of_a_fitting_stack_without_growing_it() {
    let badge = sized(10.0, 10.0)
        .anchor(Anchor::TopRight)
        .offset(UiPoint::new(4.0, -4.0));
    let root = column().children([
        sized(5.0, 20.0),
        stack().children([sized(50.0, 30.0), badge]),
    ]);

    let layout = layout(&root);

    assert_eq!(rect(&layout, &[1]), [0.0, 20.0, 50.0, 30.0]);
    assert_eq!(rect(&layout, &[1, 1]), [44.0, 16.0, 10.0, 10.0]);
}

#[test]
fn a_wrapping_row_starts_a_line_when_the_next_child_does_not_fit() {
    let sizes = [(50.0, 20.0), (60.0, 10.0), (40.0, 30.0), (50.0, 10.0)];
    let root = wrapping_row()
        .gap(10.0)
        .line_gap(5.0)
        .children(sizes.map(|(width, height)| sized(width, height)));
    let places = |width| {
        let rects = child_rects(&root, width, 300.0);
        rects
            .iter()
            .map(|rect| (rect[0], rect[1]))
            .collect::<Vec<_>>()
    };
    let size = |width| rect(&layout_in(&root, width, 300.0), &[]);

    let one_line = [(0.0, 0.0), (60.0, 0.0), (130.0, 0.0), (180.0, 0.0)];
    assert_eq!(places(230.0), one_line);
    assert_eq!(size(400.0), [0.0, 0.0, 230.0, 30.0]);
    // One point less, and the last starts a line.
    assert_eq!(places(229.0)[3], (0.0, 35.0));
    assert_eq!(size(229.0), [0.0, 0.0, 170.0, 45.0]);
    let two_and_two = [(0.0, 0.0), (60.0, 0.0), (0.0, 25.0), (50.0, 25.0)];
    assert_eq!(places(120.0), two_and_two);
    assert_eq!(size(120.0), [0.0, 0.0, 120.0, 55.0]);
    let one_each = [(0.0, 0.0), (0.0, 25.0), (0.0, 40.0), (0.0, 75.0)];
    assert_eq!(places(60.0), one_each);
    assert_eq!(size(60.0), [0.0, 0.0, 60.0, 85.0]);
}

#[test]
fn each_line_of_a_wrapping_row_aligns_and_shares_its_space_as_a_row() {
    let fill = sized_box().width(FILL).height(FILL);
    let root = wrapping_row()
        .width(FILL)
        .gap(10.0)
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::End)
        .children([
            sized(50.0, 20.0),
            sized(30.0, 10.0),
            sized(60.0, 10.0),
            fill.min_width(UiLength::Px(20.0)),
        ]);
    assert_eq!(
        child_rects(&root, 100.0, 300.0),
        [
            [10.0, 0.0, 50.0, 20.0],
            [70.0, 5.0, 30.0, 10.0],
            [0.0, 20.0, 60.0, 10.0],
            [70.0, 20.0, 30.0, 10.0],
        ]
    );
}

#[test]
fn a_child_wider_than_its_wrapping_row_shrinks_unless_told_not_to() {
    let row = |wide: Element| wrapping_row().children([sized(20.0, 10.0), wide]);
    let wide = || sized(150.0, 10.0);
    let shrunk = child_rects(&row(wide()), 100.0, 300.0);
    assert_eq!(shrunk[1], [0.0, 10.0, 100.0, 10.0]);
    let whole = child_rects(&row(wide().flex_shrink(0.0)), 100.0, 300.0);
    assert_eq!(whole[1], [0.0, 10.0, 150.0, 10.0]);
}

#[test]
fn lines_that_do_not_fit_the_height_stick_out_or_scroll() {
    let boxes = || (0..3).map(|_| sized(60.0, 20.0));
    let fixed = wrapping_row()
        .width(UiLength::Px(100.0))
        .height(UiLength::Px(30.0));
    let layout = layout(&fixed.children(boxes()));
    assert_eq!(rect(&layout, &[]), [0.0, 0.0, 100.0, 30.0]);
    assert_eq!(rect(&layout, &[2]), [0.0, 40.0, 60.0, 20.0]);

    let area = ScrollArea::new("area")
        .build()
        .child(wrapping_row().children(boxes()));
    let layout = layout_in(&area, 100.0, 30.0);
    assert_eq!(rect(&layout, &[0]), [0.0, 0.0, 60.0, 60.0]);
    assert_eq!(layout.scroll.as_ref().unwrap().max_offset(), 30.0);
}

#[test]
fn a_panel_fits_the_lines_that_siblings_leave_room_for() {
    let boxes = || (0..4).map(|_| sized(40.0, 10.0));
    // Each half is 90 wide, so two boxes fit on a line and not four.
    let halves = row().width(FILL).children([
        wrapping_row().width(FILL).children(boxes()),
        auto_grid(40.0).width(FILL).children(boxes()),
    ]);
    let root = column().width(FILL).children([halves, sized(20.0, 5.0)]);

    let layout = layout_in(&root, 180.0, 300.0);

    assert_eq!(rect(&layout, &[0]), [0.0, 0.0, 180.0, 20.0]);
    assert_eq!(rect(&layout, &[0, 0, 2]), [0.0, 10.0, 40.0, 10.0]);
    assert_eq!(rect(&layout, &[0, 1, 3]), [135.0, 10.0, 40.0, 10.0]);
    assert_eq!(rect(&layout, &[1])[1], 20.0);
}

#[test]
fn grid_columns_are_fixed_fit_their_cells_or_share_the_rest() {
    let columns = [
        UiLength::Px(30.0),
        UiLength::Auto,
        FILL,
        UiLength::Percent(0.1),
        FILL,
    ];
    let cell = || sized_box().width(FILL).height(UiLength::Px(10.0));
    let root = grid(columns)
        .width(FILL)
        .gap(5.0)
        .line_gap(3.0)
        .children([cell(), sized(40.0, 10.0), cell(), cell(), cell()])
        .children([cell(), sized(50.0, 25.0), cell().height(FILL)]);
    for width in [200.0, 400.0] {
        let tenth = width * 0.1;
        let share = (width - 20.0 - 30.0 - 50.0 - tenth) / 2.0;
        assert_eq!(
            child_rects(&root, width, 300.0),
            [
                [0.0, 0.0, 30.0, 10.0],
                [35.0, 0.0, 40.0, 10.0],
                [90.0, 0.0, share, 10.0],
                [95.0 + share, 0.0, tenth, 10.0],
                [100.0 + share + tenth, 0.0, share, 10.0],
                [0.0, 13.0, 30.0, 10.0],
                [35.0, 13.0, 50.0, 25.0],
                [90.0, 13.0, share, 25.0],
            ]
        );
    }
}

#[test]
fn a_grid_without_a_width_fits_its_columns() {
    let cells = [sized(20.0, 10.0), sized(30.0, 10.0), sized(50.0, 15.0)];
    let root = grid([UiLength::Px(40.0), FILL, FILL])
        .gap(5.0)
        .children(cells);
    // Columns that share are as wide as the widest of their cells.
    assert_eq!(rect(&layout(&root), &[]), [0.0, 0.0, 150.0, 15.0]);
    assert_eq!(child_rects(&root, 400.0, 300.0)[2][0], 100.0);

    let empty = grid([]).line_gap(9.0).padding(EdgeInsets::all(4.0));
    assert_eq!(rect(&layout(&empty), &[]), [0.0, 0.0, 8.0, 8.0]);
}

#[test]
fn a_child_lies_in_its_grid_cell_as_in_a_stack() {
    let root = grid([UiLength::Px(50.0), UiLength::Px(50.0)]).children([
        sized(10.0, 40.0),
        sized(20.0, 10.0).anchor(Anchor::CenterRight),
        sized(80.0, 10.0),
    ]);
    let rects = child_rects(&root, 400.0, 300.0);
    assert_eq!(rects[1], [80.0, 15.0, 20.0, 10.0]);
    assert_eq!(rects[2], [0.0, 40.0, 50.0, 10.0]);
}

#[test]
fn a_narrow_grid_takes_width_from_fitting_columns_and_keeps_fixed_ones() {
    let columns = [UiLength::Px(40.0), UiLength::Auto, UiLength::Auto, FILL];
    let cell = |width| sized(width, 10.0);
    let root = grid(columns)
        .width(FILL)
        .children([cell(40.0), cell(60.0), cell(20.0), cell(30.0)]);
    let widths = |width| {
        let rects = child_rects(&root, width, 300.0);
        rects.iter().map(|rect| rect[2]).collect::<Vec<_>>()
    };
    assert_eq!(widths(150.0), [40.0, 60.0, 20.0, 30.0]);
    assert_eq!(widths(130.0), [40.0, 60.0, 20.0, 10.0]);
    assert_eq!(widths(80.0), [40.0, 30.0, 10.0, 0.0]);
    // Fixed columns stick out when even they do not fit.
    assert_eq!(widths(30.0), [40.0, 0.0, 0.0, 0.0]);
}

#[test]
fn an_auto_grid_has_as_many_columns_as_fit() {
    let cards = |count: usize| {
        let card = || sized_box().width(FILL).height(UiLength::Px(20.0));
        auto_grid(100.0)
            .width(FILL)
            .gap(10.0)
            .line_gap(4.0)
            .children((0..count).map(|_| card()))
    };
    let place = |count, width, index: usize| child_rects(&cards(count), width, 300.0)[index];

    assert_eq!(place(3, 320.0, 2), [220.0, 0.0, 100.0, 20.0]);
    assert_eq!(place(3, 319.0, 1), [164.5, 0.0, 154.5, 20.0]);
    assert_eq!(place(3, 319.0, 2), [0.0, 24.0, 154.5, 20.0]);
    assert_eq!(place(3, 209.0, 2), [0.0, 48.0, 209.0, 20.0]);
    // Narrower than a column, and wider than all the cards need.
    assert_eq!(place(3, 60.0, 2), [0.0, 48.0, 60.0, 20.0]);
    assert_eq!(place(2, 610.0, 1), [310.0, 0.0, 300.0, 20.0]);
    // A panel around it fits the rows.
    for (width, height) in [(320.0, 20.0), (209.0, 68.0)] {
        let panel = layout_in(&column().child(cards(3)), width, 300.0);
        assert_eq!(rect(&panel, &[])[3], height);
    }
}
