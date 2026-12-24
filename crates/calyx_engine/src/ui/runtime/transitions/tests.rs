use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use crate::ui::tests::hud::{focus, painted_text, rect, style, Hud};
use crate::ui::tests::{no_pointer, pointer_dt};
use crate::ui::*;

const VIEW: UiSize = UiSize::new(400.0, 200.0);
const DARK: UiColor = UiColor::rgba(0, 0, 0, 255);
const LIGHT: UiColor = UiColor::rgba(200, 100, 40, 255);
/// One second at an even pace, so that the time passed is the part that shows.
const EVEN: Transition = Transition::new(1.0, Easing::Linear);

fn hud() -> Hud {
    Hud::new(Theme::default(), VIEW)
}

fn dark_box() -> Element {
    sized_box()
        .id("box")
        .transition(EVEN)
        .background(DARK)
        .width(UiLength::Px(100.0))
        .height(UiLength::Px(50.0))
}

fn light_box() -> Element {
    dark_box().background(LIGHT)
}

/// The red of the box after a frame of `seconds` in which the game gives `root`.
fn red(hud: &mut Hud, root: &Element, seconds: f32) -> u8 {
    let frame = hud.frame(root, no_pointer(seconds));
    style(&frame, "box").background.r
}

#[test]
fn a_style_the_game_changes_blends_over_the_duration() {
    let mut hud = hud();
    assert_eq!(red(&mut hud, &dark_box(), 0.25), 0);
    assert_eq!(red(&mut hud, &light_box(), 0.25), 50);
    assert_eq!(red(&mut hud, &light_box(), 0.25), 100);
    assert_eq!(red(&mut hud, &light_box(), 0.0), 100);
    assert_eq!(red(&mut hud, &light_box(), 0.75), 200);
    assert_eq!(red(&mut hud, &light_box(), 0.25), 200);
}

#[test]
fn every_style_value_that_can_blend_does() {
    let from = StylePatch::default()
        .width(UiLength::Px(20.0))
        .height(UiLength::Percent(0.5))
        .margin(EdgeInsets::all(2.0))
        .padding(EdgeInsets::ZERO)
        .gap(0.0)
        .offset(UiPoint::ZERO)
        .background(DARK)
        .text_color(DARK)
        .border(Border::solid(DARK, 0.0))
        .radius(CornerRadius::all(0.0))
        .opacity(0.0)
        .font_size(10.0)
        .text_outline(TextOutline::solid(DARK, 0.0))
        .transform(UiTransform::identity());
    let to = StylePatch::default()
        .width(UiLength::Px(40.0))
        .height(UiLength::Percent(1.0))
        .margin(EdgeInsets::all(4.0))
        .padding(EdgeInsets::symmetric(8.0, 4.0))
        .gap(6.0)
        .offset(UiPoint::new(10.0, -10.0))
        .background(LIGHT)
        .text_color(LIGHT)
        .border(Border::solid(LIGHT, 4.0))
        .radius(CornerRadius::top(8.0))
        .opacity(1.0)
        .font_size(20.0)
        .text_outline(TextOutline::solid(LIGHT, 2.0))
        .transform(UiTransform {
            scale: 2.0,
            ..UiTransform::tilt_degrees(0.0, 20.0)
        });
    let half = UiColor::rgba(100, 50, 20, 255);
    let expected = StylePatch::default()
        .width(UiLength::Px(30.0))
        .height(UiLength::Percent(0.75))
        .margin(EdgeInsets::all(3.0))
        .padding(EdgeInsets::symmetric(4.0, 2.0))
        .gap(3.0)
        .offset(UiPoint::new(5.0, -5.0))
        .background(half)
        .text_color(half)
        .border(Border::solid(half, 2.0))
        .radius(CornerRadius::top(4.0))
        .opacity(0.5)
        .font_size(15.0)
        .text_outline(TextOutline::solid(half, 1.0))
        .transform(UiTransform {
            scale: 1.5,
            ..UiTransform::tilt_degrees(0.0, 10.0)
        });
    let element = |patch: &StylePatch| column().id("box").transition(EVEN).style(patch.clone());
    let mut hud = hud();
    hud.frame(&element(&from), no_pointer(0.0));
    let frame = hud.frame(&element(&to), no_pointer(0.5));
    let shown = style(&frame, "box");
    let mut blended = shown.clone();
    expected.apply_to(&mut blended);
    assert_eq!(*shown, blended);
    let frame = hud.frame(&element(&to), no_pointer(0.5));
    let shown = style(&frame, "box");
    let mut ended = shown.clone();
    to.apply_to(&mut ended);
    assert_eq!(*shown, ended);
}

#[test]
fn values_that_cannot_blend_change_at_once() {
    let before = dark_box().align_items(AlignItems::Start);
    let after = light_box()
        .align_items(AlignItems::End)
        .pointer_events(PointerEvents::None)
        .width(UiLength::Percent(0.5));
    let mut hud = hud();
    hud.frame(&before, no_pointer(0.0));
    let frame = hud.frame(&after, no_pointer(0.5));
    let shown = style(&frame, "box");
    assert_eq!(shown.align_items, AlignItems::End);
    assert_eq!(shown.pointer_events, PointerEvents::None);
    assert_eq!(shown.width, UiLength::Percent(0.5));
    assert_eq!(shown.background.r, 100);
}

#[test]
fn turning_back_partway_goes_on_from_what_is_on_screen() {
    let mut hud = hud();
    red(&mut hud, &dark_box(), 0.0);
    assert_eq!(red(&mut hud, &light_box(), 0.5), 100);
    // Nothing moves in the moment it turns.
    assert_eq!(red(&mut hud, &dark_box(), 0.0), 100);
    assert_eq!(red(&mut hud, &dark_box(), 0.5), 50);
    assert_eq!(red(&mut hud, &light_box(), 0.0), 50);
    assert_eq!(red(&mut hud, &light_box(), 0.5), 125);
    assert_eq!(red(&mut hud, &light_box(), 0.5), 200);
}

#[test]
fn hover_press_and_focus_ease_in_and_out() {
    let red = |red| StylePatch::default().background(UiColor::rgba(red, 0, 0, 255));
    let root = dark_box()
        .hover_style(red(100))
        .pressed_style(red(200))
        .focus_style(red(40));
    let shown = |frame: UiFrame| style(&frame, "box").background.r;
    let mut hud = hud();
    hud.frame(&root, no_pointer(0.0));
    let mut point = |down, seconds| shown(hud.frame(&root, pointer_dt(9.0, 9.0, down, seconds)));
    assert_eq!(point(false, 0.5), 50);
    assert_eq!(point(false, 0.5), 100);
    assert_eq!(point(true, 0.5), 150);
    assert_eq!(point(true, 0.5), 200);
    assert_eq!(point(false, 0.5), 150);
    assert_eq!(point(false, 0.5), 100);
    assert_eq!(shown(hud.frame(&root, no_pointer(0.5))), 50);
    assert_eq!(shown(hud.frame(&root, no_pointer(0.5))), 0);

    let focused = UiInput {
        delta_time: 0.5,
        ..focus("box")
    };
    assert_eq!(shown(hud.frame(&root, focused)), 20);
    assert_eq!(shown(hud.frame(&root, no_pointer(0.5))), 40);
}

#[test]
fn the_style_changed_to_decides_the_transition() {
    let fades_out = dark_box().hover_style(
        StylePatch::default()
            .background(LIGHT)
            .transition(Transition::NONE),
    );
    let shown = |frame: UiFrame| style(&frame, "box").background.r;
    let mut hud = hud();
    hud.frame(&fades_out, no_pointer(0.0));
    let over = pointer_dt(9.0, 9.0, false, 0.1);
    assert_eq!(shown(hud.frame(&fades_out, over)), 200);
    assert_eq!(shown(hud.frame(&fades_out, no_pointer(0.5))), 100);
}

#[test]
fn a_zero_duration_or_no_id_changes_at_once() {
    let at_once = |root: Element| root.transition(Transition::new(0.0, Easing::Linear));
    let mut hud = hud();
    red(&mut hud, &at_once(dark_box()), 0.1);
    assert_eq!(red(&mut hud, &at_once(light_box()), 0.0), 200);

    let nameless = |color| {
        let text = text("score").transition(EVEN).text_color(color);
        column().child(text)
    };
    hud.frame(&nameless(DARK), no_pointer(0.1));
    let frame = hud.frame(&nameless(LIGHT), no_pointer(0.1));
    assert_eq!(painted_text(&frame, "score").color, LIGHT);
}

#[test]
fn a_transition_that_comes_with_a_change_eases_the_next_one() {
    let plain = sized_box().id("box").background(DARK);
    let mut hud = hud();
    red(&mut hud, &plain, 0.0);
    assert_eq!(red(&mut hud, &light_box(), 0.5), 200);
    assert_eq!(red(&mut hud, &dark_box(), 0.5), 100);
}

#[test]
fn losing_the_transition_partway_ends_it_in_that_frame() {
    let mut hud = hud();
    red(&mut hud, &dark_box(), 0.0);
    assert_eq!(red(&mut hud, &light_box(), 0.5), 100);
    let plain = sized_box().id("box").background(LIGHT);
    assert_eq!(red(&mut hud, &plain, 0.0), 200);
}

#[test]
fn an_element_that_returns_starts_at_its_style() {
    let mut hud = hud();
    red(&mut hud, &dark_box(), 0.0);
    assert_eq!(red(&mut hud, &light_box(), 0.5), 100);
    hud.frame(&column(), no_pointer(0.1));
    assert_eq!(red(&mut hud, &light_box(), 0.1), 200);
    hud.frame(&column(), no_pointer(0.1));
    assert_eq!(red(&mut hud, &dark_box(), 0.1), 0);
}

#[test]
fn a_look_gives_its_widget_a_transition() {
    let theme = Theme::default().eased(EVEN);
    let look = theme.buttons.secondary;
    let half = look.resting.background.lerp(look.selected.background, 0.5);
    let shown = |root: fn() -> Element| {
        let mut hud = Hud::new(theme, VIEW);
        hud.frame(&root(), no_pointer(0.0));
        let frame = hud.frame(&root().selected(true), no_pointer(0.5));
        style(&frame, "go").clone()
    };
    let eased = shown(|| button("Go").id("go"));
    assert_eq!(eased.background, half);
    assert_eq!(eased.border.width, 1.5);
    // Its own transition goes first.
    let own = shown(|| button("Go").id("go").transition(Transition::NONE));
    assert_eq!(own.background, look.selected.background);
    // So does the look it is given.
    let given = shown(|| {
        let look = Theme::default().buttons.secondary;
        button("Go").id("go").look(look)
    });
    assert_eq!(given.background, look.selected.background);
}

#[test]
fn elements_in_dialogs_and_tooltips_ease_too() {
    let root = |color: UiColor| {
        let mark = |id: &str| dark_box().id(id).background(color);
        let tipped = dark_box().tooltip(mark("tip"));
        let dialog = Dialog::new("dialog").build().child(mark("mark"));
        column().child(tipped).child(dialog)
    };
    let mut hud = hud();
    hud.frame(&root(DARK), no_pointer(0.0));
    let frame = hud.frame(&root(LIGHT), no_pointer(0.5));
    assert_eq!(style(&frame, "mark").background.r, 100);

    let root = |color: UiColor| {
        let tip = dark_box().id("tip").background(color);
        dark_box().tooltip(tip)
    };
    let over = |seconds| pointer_dt(9.0, 9.0, false, seconds);
    hud.frame(&root(DARK), over(1.0));
    hud.frame(&root(DARK), over(1.0));
    let frame = hud.frame(&root(LIGHT), over(0.5));
    assert_eq!(style(&frame, "tip").background.r, 100);
}

/// Counts the layouts of a HUD.
struct Counted(Arc<AtomicUsize>);

impl UiWidget for Counted {
    fn content_size(&self, _ui: &UiContext, _style: &Style, _max: UiSize) -> UiSize {
        self.0.fetch_add(1, Ordering::Relaxed);
        UiSize::ZERO
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

#[test]
fn only_a_change_that_takes_other_space_lays_out_again() {
    let count = Arc::new(AtomicUsize::new(0));
    let mut hud = hud();
    // How often a frame of 0.4 seconds lays out, and its result, which must be
    // that of a layout in the state it ends in.
    let mut frame = |element: Element| {
        let root = row().children([element, dark_box().id("next")]);
        let root = root.child(Element::new(Counted(count.clone())));
        count.store(0, Ordering::Relaxed);
        let frame = hud.frame(&root, no_pointer(0.4));
        let layouts = count.load(Ordering::Relaxed);
        let view = UiRect::from_min_size(UiPoint::ZERO, VIEW);
        let ui = UiContext::default();
        let expected = layout_tree(&root, &ui, view, &hud.theme, &hud.runtime.state);
        assert!(frame.layout == expected);
        assert_eq!(
            frame.paint_commands,
            collect_paint_commands(&root, &expected, view)
        );
        (layouts, frame)
    };
    assert_eq!(frame(dark_box()).0, 1, "it enters");
    assert_eq!(frame(dark_box()).0, 1, "it rests");
    let painted = || {
        light_box()
            .text_color(LIGHT)
            .border(Border::solid(LIGHT, 3.0))
            .radius(CornerRadius::all(9.0))
            .opacity(0.5)
            .text_outline(TextOutline::solid(LIGHT, 1.0))
            .transform(UiTransform::tilt_degrees(0.0, 9.0))
    };
    for time in ["starts", "goes on", "ends"] {
        let (layouts, frame) = frame(painted());
        assert_eq!(layouts, 1, "a change of paint {time}");
        assert_ne!(style(&frame, "box").background, DARK);
    }
    let wide = || painted().width(UiLength::Px(200.0));
    let places = [140.0, 180.0, 200.0].map(|place| {
        let (layouts, frame) = frame(wide());
        assert_eq!(layouts, 2, "a change of width");
        (rect(&frame, "next").min.x - place).abs()
    });
    assert!(places.iter().all(|miss| *miss < 0.01), "{places:?}");
    assert_eq!(frame(wide()).0, 1, "it rests again");
}

#[test]
fn text_that_shrinks_to_fit_keeps_its_size_while_its_color_changes() {
    let name = |color| {
        fitted_text("A name that is far too long", 6.0)
            .id("name")
            .transition(EVEN)
            .width(UiLength::Px(80.0))
            .text_color(color)
    };
    let mut hud = hud();
    let before = hud.frame(&name(DARK), no_pointer(0.0));
    let after = hud.frame(&name(LIGHT), no_pointer(0.5));
    let shown = style(&after, "name");
    assert_eq!(shown.text_color.r, 100);
    assert!(shown.font_size < 16.0);
    assert_eq!(shown.font_size, style(&before, "name").font_size);
}
