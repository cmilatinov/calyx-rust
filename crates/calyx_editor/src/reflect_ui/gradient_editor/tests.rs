use super::*;
use crate::reflect_ui::test_harness::{assert_drag, InspectorHarness};
use crate::reflect_ui::type_inspector::InspectorContext;

fn gradient() -> Gradient {
    Gradient::new(vec![
        GradientKey::rgba(0.0, [1.0, 0.0, 0.0, 1.0]),
        GradientKey::rgba(0.5, [0.0, 1.0, 0.0, 1.0]),
        GradientKey::rgba(1.0, [0.0, 0.0, 1.0, 0.0]),
    ])
}

/// The middle of the marker at `time`.
fn marker(h: &InspectorHarness, time: f32) -> UiPoint {
    let (strip, markers) = parts(h.rect(":strip"));
    UiPoint::new(TimeSpan::new(strip).to_x(time), markers.center().y)
}

#[test]
fn keys_move_only_between_their_neighbours() {
    let gradient = gradient();
    assert_eq!(time_bounds(&gradient, 0), (0.0, 0.5));
    assert_eq!(time_bounds(&gradient, 1), (0.0, 1.0));
    assert_eq!(time_bounds(&gradient, 2), (0.5, 1.0));
}

#[test]
fn time_span_round_trips_times() {
    let span = TimeSpan::new(UiRect::from_min_size(
        UiPoint::new(10.0, 0.0),
        UiSize::new(110.0, 20.0),
    ));
    assert_eq!(span.to_x(0.0), 15.0);
    assert_eq!(span.to_x(1.0), 115.0);
    assert!((span.to_time(span.to_x(0.3)) - 0.3).abs() < 1e-6);
}

/// Dragging a marker moves its key and clicking the strip adds one, each reported as a
/// change.
#[test]
fn the_editor_drags_and_adds_keys() {
    let mut h = InspectorHarness::new();
    let mut gradient = gradient();
    let mut show = |ui: &mut InspectorUi, _: &InspectorContext| ui.gradient(&mut gradient);

    assert!(h.idle(3, &mut show).iter().all(|it| it.is_none()));
    let steps = [(-40.0, 0.0), (-100.0, 0.0)];
    assert_drag(&h.drag_through(marker(&h, 0.5), &steps, &mut show));

    let strip = h.rect(":strip");
    let point = UiPoint::new(strip.min.x + strip.width() * 0.75, strip.min.y + 5.0);
    let add = h.click_at(point, &mut show);
    assert_eq!(add.iter().filter(|response| response.changed).count(), 1);
    drop(show);
    assert_eq!(gradient.keys.len(), 4);
    assert!(gradient.keys[1].time < 0.5, "{gradient:?}");
    let added = gradient.keys[2];
    assert!((added.time - 0.75).abs() < 0.05, "{gradient:?}");
    let between = &gradient.keys[3];
    assert!(added.color.z > 0.0 && added.color.z < between.color.z);
}

/// Clicking a marker selects its key and shows its color, which opens a picker; Delete
/// then removes the key, but never the last one.
#[test]
fn a_selected_key_shows_its_color_and_deletes() {
    let mut h = InspectorHarness::new();
    let mut three = gradient();
    let mut show = |ui: &mut InspectorUi, _: &InspectorContext| ui.gradient(&mut three);

    h.idle(2, &mut show);
    assert!(!h.shows("/Color"));
    h.click_at(marker(&h, 1.0), &mut show);
    h.click("/Color", &mut show);
    assert!(h.shows("/Color:picker"));
    h.press_key(UiKey::Escape, &mut show);
    h.idle(8, &mut show);
    assert!(!h.shows("/Color:picker"));

    h.click_at(marker(&h, 1.0), &mut show);
    let delete = h.press_key(UiKey::Delete, &mut show);
    assert!(delete.iter().any(|response| response.changed));
    drop(show);
    assert_eq!(three.keys.len(), 2);

    let mut h = InspectorHarness::new();
    let mut single = Gradient::new(vec![GradientKey::rgba(0.5, [1.0; 4])]);
    let mut show = |ui: &mut InspectorUi, _: &InspectorContext| ui.gradient(&mut single);
    h.idle(2, &mut show);
    h.click_at(marker(&h, 0.5), &mut show);
    h.press_key(UiKey::Delete, &mut show);
    h.right_click_at(marker(&h, 0.5), &mut show);
    h.click(":delete", &mut show);
    drop(show);
    assert_eq!(single.keys.len(), 1);
}

#[test]
fn the_menu_of_a_marker_deletes_its_key() {
    let mut h = InspectorHarness::new();
    let mut gradient = gradient();
    let mut show = |ui: &mut InspectorUi, _: &InspectorContext| ui.gradient(&mut gradient);
    h.idle(2, &mut show);
    h.right_click_at(marker(&h, 0.5), &mut show);
    h.click(":delete", &mut show);
    drop(show);
    let times: Vec<_> = gradient.keys.iter().map(|key| key.time).collect();
    assert_eq!(times, [0.0, 1.0]);
}

/// The strip takes no more width than there is, however narrow.
#[test]
fn the_editor_fits_a_narrow_inspector() {
    let mut h = InspectorHarness::new();
    h.size = UiSize::new(40.0, 200.0);
    let mut gradient = gradient();
    h.idle(1, &mut |ui, _| ui.gradient(&mut gradient));
    let rect = h.rect(":strip");
    assert!(rect.width() <= 40.0, "{rect:?}");
}
