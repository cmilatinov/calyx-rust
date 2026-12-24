use std::sync::atomic::{AtomicUsize, Ordering};

use crate::ui::fitted_text::shrink_to_fit;
use crate::ui::tests::hud::{painted_text, rect, Hud};
use crate::ui::*;

const VIEW: UiSize = UiSize::new(800.0, 400.0);
const NAME: &str = "Alexandra the Great";
const SIZE: f32 = 20.0;
const MIN: f32 = 11.0;

fn name() -> Element {
    fitted_text(NAME, MIN).font_size(SIZE).id("name")
}

fn frame(root: &Element) -> UiFrame {
    Hud::new(Theme::default(), VIEW).frame(root, UiInput::default())
}

fn width_at(size: f32) -> f32 {
    let ui = UiContext::default();
    ui.measure_text(UiFont::Regular, size, NAME).width
}

#[test]
fn text_with_room_keeps_its_size() {
    let fitting = frame(&name());
    assert_eq!(painted_text(&fitting, NAME).font_size, SIZE);
    assert_eq!(rect(&fitting, "name").width(), width_at(SIZE));
    let exact = frame(&name().width(UiLength::Px(width_at(SIZE))));
    assert_eq!(painted_text(&exact, NAME).font_size, SIZE);
}

#[test]
fn text_shrinks_to_the_largest_size_that_fits() {
    for width in [width_at(SIZE) - 1.0, width_at(16.0), width_at(MIN)] {
        let shrunk = frame(&name().width(UiLength::Px(width)));
        let size = painted_text(&shrunk, NAME).font_size;
        assert!((MIN..SIZE).contains(&size));
        assert!(width_at(size) <= width, "{size} does not fit");
        assert!(width_at(size + 1.0) > width, "{size} is too small");
    }
}

#[test]
fn text_too_wide_at_its_smallest_size_is_cut() {
    let narrow = frame(&name().width(UiLength::Px(40.0)));
    let text = painted_text(&narrow, NAME);
    assert_eq!(text.font_size, MIN);
    // The backend ends text wider than this in an ellipsis.
    assert!(!text.wrap);
    assert_eq!(text.max_width, Some(40.0));
    assert!(width_at(MIN) > 40.0);
}

#[test]
fn text_shrinks_to_what_limits_and_siblings_leave_it() {
    let room = width_at(14.0);
    let shrunk = |root: Element| painted_text(&frame(&root), NAME).font_size;
    assert_eq!(shrunk(name().max_width(UiLength::Px(room))), 14.0);
    let beside = row().width(UiLength::Px(room + 100.0)).children([
        sized_box().width(UiLength::Px(100.0)).flex_shrink(0.0),
        name().width(UiLength::Fill),
    ]);
    assert_eq!(shrunk(beside), 14.0);
    let padded = name()
        .padding(EdgeInsets::all(10.0))
        .width(UiLength::Px(room + 20.0));
    assert_eq!(shrunk(padded), 14.0);
}

#[test]
fn shrunk_text_keeps_the_height_of_its_full_size() {
    let full = rect(&frame(&name()), "name").height();
    let shrunk = frame(&name().max_width(UiLength::Px(width_at(12.0))));
    assert_eq!(rect(&shrunk, "name").height(), full);
    let middle = full / 2.0;
    assert_eq!(painted_text(&shrunk, NAME).position.y, middle);
}

#[test]
fn text_in_a_scaled_hud_fits_in_the_view() {
    let theme = Theme::default().scaled_to(UiSize::new(1600.0, 800.0), 0.1);
    let mut hud = Hud::new(theme, VIEW);
    // Half as large, so 20 units are 10 points.
    let root = name().width(UiLength::Px(130.0));
    let frame = hud.frame(&root, UiInput::default());
    let text = painted_text(&frame, NAME);
    assert_eq!(text.max_width, Some(65.0));
    assert!(text.font_size < 10.0 && text.font_size >= MIN / 2.0);
    assert!(width_at(text.font_size) <= 65.0);
}

/// Text that counts how often it is measured.
struct Counted {
    text: &'static str,
    measured: AtomicUsize,
}

impl UiWidget for Counted {
    fn content_size(&self, ui: &UiContext, style: &Style, _max: UiSize) -> UiSize {
        self.measured.fetch_add(1, Ordering::Relaxed);
        ui.measure_text(style.font, style.font_size, self.text)
    }

    fn paint(&self, _node: &LayoutNode, _commands: &mut Vec<PaintCommand>) {}
}

#[test]
fn shrinking_measures_at_most_four_times() {
    let ui = UiContext::default();
    let texts = [NAME, "Bartholomew", "WWWWWWWW", "7"];
    for text in texts {
        for size in [14.0, 18.0, 24.0, 40.0] {
            for room in 1..400 {
                let widget = Counted {
                    text,
                    measured: AtomicUsize::new(0),
                };
                let mut style = Style {
                    font_size: size,
                    ..Default::default()
                };
                let room = UiSize::new(room as f32, 50.0);
                shrink_to_fit(&widget, &ui, &mut style, room, MIN);
                let measured = widget.measured.into_inner();
                assert!(measured <= 4, "{measured} for {text} at {size} in {room:?}");
            }
        }
    }
}
