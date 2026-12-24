use crate::ui::tests::hud::{focus, Hud};
use crate::ui::*;

const VIEW: UiSize = UiSize::new(800.0, 400.0);
const GREEN: ColorRole = ColorRole::new(
    UiColor::rgba(20, 200, 60, 255),
    UiColor::rgba(0, 10, 0, 255),
);

/// A look with a color of its own in each state, so that a test can tell them
/// apart.
fn telling_look() -> WidgetLook {
    let state = |shade| {
        let color = |blue| UiColor::rgba(shade, 0, blue, 255);
        StateLook::new(color(0), color(1), color(2))
    };
    WidgetLook {
        resting: state(10),
        hovered: state(20),
        pressed: state(30),
        focused: state(40),
        selected: state(50),
        disabled: state(60),
        transition: Transition::NONE,
    }
}

/// The fill, text color and border of the first element painted with a fill.
fn painted(frame: &UiFrame) -> StateLook {
    let mut look = StateLook::default();
    for command in frame.paint_commands.iter().rev() {
        match command {
            PaintCommand::FillRect { color, .. } => look.background = *color,
            PaintCommand::Text(text) => look.text = text.color,
            PaintCommand::StrokeRect { border, .. } => look.border = border.color,
            _ => {}
        }
    }
    look
}

fn go() -> Element {
    button("Go").id("go")
}

#[test]
fn a_button_has_the_look_of_the_state_it_is_in() {
    let look = telling_look();
    let hud = || Hud::new(Theme::default(), VIEW);
    let button = go().look(look);
    let resting = hud().frame(&button, UiInput::default());
    assert_eq!(painted(&resting), look.resting);
    assert_eq!(
        painted(&hud().point(&button, 5.0, 5.0, false)),
        look.hovered
    );
    assert_eq!(painted(&hud().point(&button, 5.0, 5.0, true)), look.pressed);
    assert_eq!(painted(&hud().frame(&button, focus("go"))), look.focused);

    let selected = go().look(look).selected(true);
    assert_eq!(
        painted(&hud().point(&selected, 5.0, 5.0, false)),
        look.selected
    );
    assert_eq!(
        painted(&hud().point(&selected, 5.0, 5.0, true)),
        look.pressed
    );
    let disabled = go().look(look).disabled(true);
    assert_eq!(
        painted(&hud().point(&disabled, 5.0, 5.0, true)),
        look.disabled
    );
}

#[test]
fn a_game_replaces_the_look_of_a_role_or_of_one_element() {
    let mut theme = Theme::default();
    theme.buttons.secondary = telling_look();
    let mut hud = Hud::new(theme, VIEW);
    let resting = |hud: &mut Hud, element: &Element| painted(&hud.frame(element, no_input()));
    assert_eq!(resting(&mut hud, &go()), telling_look().resting);

    let own = go().look(theme.colors.filled(GREEN));
    let look = resting(&mut hud, &own);
    assert_eq!((look.background, look.text), (GREEN.color, GREEN.on));

    // What the element sets itself wins over the look, also under the pointer.
    let red = go().background(UiColor::rgba(255, 0, 0, 255));
    let hovered = painted(&hud.point(&red, 5.0, 5.0, false));
    assert_eq!(hovered.background, UiColor::rgba(255, 0, 0, 255));
    assert_eq!(hovered.text, telling_look().hovered.text);
}

fn no_input() -> UiInput {
    UiInput::default()
}

#[test]
fn the_default_looks_use_the_color_roles_of_the_theme() {
    let colors = ColorRoles {
        primary: GREEN,
        ..Default::default()
    };
    let theme = Theme::new(colors);
    let mut hud = Hud::new(theme, VIEW);
    let looks = theme.buttons;

    let primary = go().look(looks.primary);
    let resting = painted(&hud.frame(&primary, no_input()));
    assert_eq!((resting.background, resting.text), (GREEN.color, GREEN.on));
    assert_ne!(
        painted(&hud.point(&primary, 5.0, 5.0, false)).background,
        GREEN.color
    );

    let mut hud = Hud::new(theme, VIEW);
    let destructive = go().look(looks.destructive);
    let resting = painted(&hud.frame(&destructive, no_input()));
    assert_eq!(resting, looks.secondary.resting);
    let hovered = painted(&hud.point(&destructive, 5.0, 5.0, false));
    assert_eq!(hovered, looks.destructive.hovered);
    assert_eq!(hovered.text, colors.destructive.on);

    let chosen = go().look(looks.choice).selected(true);
    let chosen = painted(&hud.frame(&chosen, no_input()));
    assert_eq!(chosen.border, colors.ring);
    // Every role looks the same while disabled.
    for look in [looks.primary, looks.destructive, looks.choice] {
        assert_eq!(look.disabled, looks.secondary.disabled);
    }
}

#[test]
fn text_takes_the_style_of_its_role() {
    const SCORE: TextStyle = TextStyle::new(UiFont::BoldItalic, 40.0, UiColor::BLACK);
    let mut theme = Theme::default();
    theme.text.title.size = 28.0;
    let root = column().children([
        text("body"),
        text("title").text_style(theme.text.title),
        text("score").text_style(SCORE),
        button("label"),
    ]);
    let frame = Hud::new(theme, VIEW).frame(&root, no_input());
    let painted: Vec<_> = frame
        .paint_commands
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Text(text) => Some(TextStyle::new(text.font, text.font_size, text.color)),
            _ => None,
        })
        .collect();
    let label = theme.text.label;
    let label = label.colored(theme.buttons.secondary.resting.text);
    assert_eq!(painted, [theme.text.body, theme.text.title, SCORE, label]);
    assert_eq!(theme.text.title.size, 28.0);
}

#[test]
fn a_disabled_button_takes_no_click_and_keeps_it_from_what_is_behind() {
    let build = |disabled| container().id("panel").child(go().disabled(disabled));
    let mut hud = Hud::new(Theme::default(), VIEW);
    assert!(hud.click(&build(false), 5.0, 5.0).clicked("go"));

    let frame = hud.click(&build(true), 5.0, 5.0);
    assert!(!frame.clicked("go") && !frame.clicked("panel"));
    assert!(frame.consumed_pointer);
    assert_eq!(frame.focused(), None);
    let frame = hud.frame(&build(true), focus("go"));
    assert_eq!(frame.focused(), None);
}

#[test]
fn a_text_field_marks_its_focus_also_with_a_border_of_its_own() {
    let ring = Theme::default().colors.ring;
    let rings = |field: Element| {
        let frame = Hud::new(Theme::default(), VIEW).frame(&field, focus("name"));
        let ring = |command: &&PaintCommand| matches!(command, PaintCommand::StrokeRect { border, .. } if border.color == ring);
        frame.paint_commands.iter().filter(ring).count()
    };
    let field = || TextField::new("name", "Al").build();
    assert_eq!(rings(field()), 1);
    assert_eq!(rings(field().border(Border::solid(UiColor::BLACK, 1.0))), 1);
}

const REFERENCE: UiSize = UiSize::new(1600.0, 800.0);

fn scaled_theme() -> Theme {
    Theme::default().scaled_to(REFERENCE, 0.25)
}

#[test]
fn the_scale_follows_the_tighter_side_of_the_view_down_to_its_minimum() {
    let scale = |width, height| {
        let theme = Theme::default().scaled_to(UiSize::new(1920.0, 1080.0), 0.6);
        theme.scale_in(UiSize::new(width, height))
    };
    assert_eq!(scale(1920.0, 1080.0), 1.0);
    assert_eq!(scale(1440.0, 1080.0), 0.75);
    assert_eq!(scale(3840.0, 2160.0), 2.0);
    assert_eq!(scale(640.0, 360.0), 0.6);
    assert_eq!(scale(0.0, 0.0), 0.6);
    assert_eq!(Theme::default().scale_in(UiSize::ZERO), 1.0);
}

#[test]
fn a_hud_paints_the_same_in_a_view_half_the_size_but_half_as_large() {
    let build = || {
        let line = |rect: UiRect| PaintCommand::Line {
            start: rect.min,
            end: rect.max,
            color: UiColor::WHITE,
            width: 4.0,
        };
        let sizes = [UiLength::Px(100.0), UiLength::Fill];
        let mut patch = StylePatch::default().padding(EdgeInsets::all(20.0));
        patch = patch.gap(8.0).radius(CornerRadius::all(6.0)).clip(true);
        column().style(patch).width(UiLength::Fill).children([
            go(),
            progress_bar(0.5, UiColor::WHITE),
            custom_paint(move |rect| vec![line(rect)])
                .width(UiLength::Percent(0.5))
                .height(UiLength::Px(40.0)),
            grid(sizes)
                .width(UiLength::Fill)
                .children([container().height(UiLength::Px(10.0)), go().id("cell")]),
        ])
    };
    // Glyphs sit on whole pixels, so text does not halve exactly.
    let shapes = |view: UiSize, scale: f32| {
        let frame = Hud::new(scaled_theme(), view).frame(&build(), no_input());
        let rects: Vec<_> = frame
            .paint_commands
            .iter()
            .filter_map(|command| match command {
                PaintCommand::Line {
                    start, end, width, ..
                } => Some([
                    start.x * scale,
                    end.x * scale,
                    (end.y - start.y) * scale,
                    width * scale,
                ]),
                PaintCommand::StrokeRect {
                    rect,
                    border,
                    radius,
                } => Some([
                    rect.min.x * scale,
                    border.width * scale,
                    radius.top_left * scale,
                    0.0,
                ]),
                PaintCommand::PushClip(rect) => Some([
                    rect.min.x * scale,
                    rect.min.y * scale,
                    rect.max.x * scale,
                    0.0,
                ]),
                _ => None,
            })
            .collect();
        rects
    };
    let full = shapes(REFERENCE, 1.0);
    assert_eq!(full.len(), 4);
    assert_eq!(full, shapes(VIEW, 2.0));
}

#[test]
fn a_scaled_button_is_clicked_where_it_is_painted() {
    let build = || {
        let button = go().width(UiLength::Px(200.0)).height(UiLength::Px(100.0));
        stack()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .child(button.anchor(Anchor::BottomRight))
    };
    let mut hud = Hud::new(scaled_theme(), VIEW);
    // Half as large, it covers the last 100 by 50 points of the view.
    assert!(hud.click(&build(), 702.0, 352.0).clicked("go"));
    assert!(hud.click(&build(), 798.0, 398.0).clicked("go"));
    assert!(!hud.click(&build(), 698.0, 352.0).clicked("go"));
    assert!(!hud.click(&build(), 702.0, 348.0).clicked("go"));
}

#[test]
fn scaled_text_is_measured_as_it_is_painted() {
    const LINE: &str = "Wide WWW and narrow iii";
    let theme = scaled_theme();
    let ui = UiContext::default().with_theme(&theme, UiSize::new(1000.0, 1000.0));
    assert_eq!(ui.scale(), 0.625);
    let painted = UiContext::default().measure_text(UiFont::Bold, 20.0 * 0.625, LINE);
    let measured = ui.measure_text(UiFont::Bold, 20.0, LINE);
    assert_eq!(measured.width * 0.625, painted.width);

    let root = text(LINE).font(UiFont::Bold).font_size(20.0);
    let frame = Hud::new(theme, UiSize::new(1000.0, 1000.0)).frame(&root, no_input());
    let [PaintCommand::Text(text)] = &frame.paint_commands[..] else {
        panic!("{:?}", frame.paint_commands);
    };
    assert_eq!(text.font_size, 12.5);
    assert!((text.max_width.unwrap() - painted.width).abs() < 0.01);
}

#[test]
fn a_scaled_scroll_area_follows_the_wheel_and_its_bar() {
    let build = || {
        let line = || container().height(UiLength::Px(100.0));
        ScrollArea::new("log")
            .bar_width(20.0)
            .build()
            .width(UiLength::Px(400.0))
            .height(UiLength::Px(200.0))
            .children((0..4).map(|_| line()))
    };
    let mut hud = Hud::new(scaled_theme(), VIEW);
    let offset = |frame: &UiFrame| {
        let node = frame.layout.find(&"log".into()).unwrap();
        node.scroll.as_ref().unwrap().offset
    };
    // The area covers 200 by 100 points of the view.
    let wheel = hud.frame(
        &build(),
        UiInput {
            pointer_position: Some(UiPoint::new(100.0, 50.0)),
            scroll: -10.0,
            ..Default::default()
        },
    );
    assert_eq!(offset(&wheel), 20.0);

    let mut hud = Hud::new(scaled_theme(), VIEW);
    hud.point(&build(), 195.0, 10.0, true);
    let dragged = hud.frame(
        &build(),
        UiInput {
            pointer_position: Some(UiPoint::new(195.0, 35.0)),
            pointer_down: true,
            ..Default::default()
        },
    );
    // The thumb moved half of the 50 points it has room for.
    assert_eq!(offset(&dragged), 100.0);
}

#[test]
fn a_scaled_text_field_selects_the_characters_under_the_pointer() {
    const VALUE: &str = "a value that is far too long for the field it is in";
    let theme = scaled_theme();
    let field = || {
        TextField::new("name", VALUE)
            .build()
            .width(UiLength::Px(200.0))
    };
    let mut hud = Hud::new(theme, VIEW);
    let edit = |frame: &UiFrame| {
        let node = frame.layout.find(&"name".into()).unwrap();
        let PaintCommand::TextField(text) = frame
            .paint_commands
            .iter()
            .find(|command| matches!(command, PaintCommand::TextField(_)))
            .unwrap()
        else {
            unreachable!()
        };
        (node.text_edit.clone().unwrap(), text.clone())
    };

    // The caret starts at the end, so the text is scrolled to show it.
    let (state, painted) = edit(&hud.frame(&field(), focus("name")));
    let style = theme.text.body;
    let size = style.size * 0.5;
    let width = |text: &str| {
        UiContext::default()
            .measure_text(style.font, size, text)
            .width
    };
    let hidden = width(VALUE) - painted.rect.width();
    assert_eq!(painted.font_size, size);
    assert!((painted.scroll - hidden).abs() < 2.0, "{painted:?}");
    assert_eq!(state.scroll * 0.5, painted.scroll);

    // Home shows the start again. A drag selects from character 2 to 7.
    let home = UiInput {
        keyboard: vec![UiKeyboardEvent::Key(UiKey::Home)],
        ..Default::default()
    };
    let (_, painted) = edit(&hud.frame(&field(), home));
    assert_eq!(painted.scroll, 0.0);
    let left = painted.rect.min.x;
    hud.point(&field(), left + width("a "), 8.0, true);
    let dragged = hud.frame(
        &field(),
        UiInput {
            pointer_position: Some(UiPoint::new(left + width("a value"), 8.0)),
            pointer_down: true,
            ..Default::default()
        },
    );
    let (state, painted) = edit(&dragged);
    assert_eq!(state.selection(), 2..7);
    assert_eq!(painted.selection, 2..7);
    assert_eq!(painted.selection_color, theme.selection);
}

#[test]
fn a_panel_takes_its_look_and_sizes_from_the_theme() {
    let mut theme = Theme::new(ColorRoles {
        surface: GREEN,
        ..Default::default()
    });
    theme.corners.md = 13.0;
    theme.spacing.xl = 30.0;
    theme.spacing.lg = 7.0;
    theme.borders.thin = 3.0;
    let side = || {
        sized_box()
            .width(UiLength::Px(50.0))
            .height(UiLength::Px(10.0))
    };
    let root = panel().id("panel").children([side(), side()]);
    let frame = Hud::new(theme, VIEW).frame(&root, no_input());
    let node = frame.layout.find(&"panel".into()).unwrap();
    assert_eq!(node.rect.size(), UiSize::new(110.0, 87.0));
    assert_eq!(node.style.background, GREEN.color);
    assert_eq!(node.style.border, Border::solid(theme.colors.border, 3.0));
    assert_eq!(node.style.radius, CornerRadius::all(13.0));
}

#[test]
fn a_scrollbar_takes_its_look_from_the_theme_unless_the_area_has_one() {
    let theme = Theme {
        scroll_bar: ScrollBarLook {
            width: 9.0,
            color: GREEN.color.with_alpha(0.5),
        },
        ..Default::default()
    };
    let bar = |area: ScrollArea| {
        let root = area
            .build()
            .width(UiLength::Px(100.0))
            .height(UiLength::Px(50.0))
            .child(sized_box().height(UiLength::Px(200.0)));
        let frame = Hud::new(theme, VIEW).frame(&root, no_input());
        match frame.paint_commands.last().cloned() {
            Some(PaintCommand::FillRect { rect, color, .. }) => (rect.width(), color),
            other => panic!("no scrollbar but {other:?}"),
        }
    };
    let own = bar(ScrollArea::new("area").bar_width(4.0).bar_color(GREEN.on));
    assert_eq!(own, (4.0, GREEN.on));
    let look = bar(ScrollArea::new("area"));
    assert_eq!(look, (9.0, theme.scroll_bar.color));
}
