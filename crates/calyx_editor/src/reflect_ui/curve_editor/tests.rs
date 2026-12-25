use super::*;
use crate::reflect_ui::test_harness::InspectorHarness;
use crate::reflect_ui::type_inspector::InspectorContext;

#[test]
fn value_range_includes_the_unit_range_for_flat_curves() {
    let range = ValueRange::fit(&Curve::constant(1.0));
    assert!(range.min < 0.0 && range.max > 1.0);
    let range = ValueRange::fit(&Curve::linear(10.0, 20.0));
    assert!(range.min < 10.0 && range.min > 0.0 && range.max > 20.0);
}

#[test]
fn a_graph_round_trips_points() {
    let graph = Graph {
        rect: UiRect::from_min_size(UiPoint::new(10.0, 20.0), UiSize::new(100.0, 50.0)),
        range: ValueRange {
            min: -1.0,
            max: 3.0,
        },
    };
    let (time, value) = graph.to_curve(graph.to_screen(0.25, 2.0));
    assert!((time - 0.25).abs() < 1e-5);
    assert!((value - 2.0).abs() < 1e-5);
}

#[test]
fn keys_move_only_between_their_neighbours() {
    let curve = Curve::new(vec![
        CurveKey::new(0.0, 0.0),
        CurveKey::new(0.4, 1.0),
        CurveKey::new(0.9, 0.0),
    ]);
    assert_eq!(time_bounds(&curve, 0), (0.0, 0.4));
    assert_eq!(time_bounds(&curve, 1), (0.0, 0.9));
    assert_eq!(time_bounds(&curve, 2), (0.4, 1.0));
}

/// The graph shows the same values until the end of a drag, so that the key stays under
/// the pointer when it goes past them.
#[test]
fn a_dragged_key_stays_under_the_pointer() {
    let mut h = InspectorHarness::new();
    let mut curve = Curve::linear(0.0, 1.0);
    let mut show = |ui: &mut InspectorUi, _: &InspectorContext| {
        ui.curve(&mut curve, Number::step(KEY_STEP));
    };
    h.idle(2, &mut show);
    let rect = h.rect(":graph");
    let range = ValueRange::fit(&Curve::linear(0.0, 1.0));
    let start = Graph::new(rect, range).to_screen(1.0, 1.0);
    h.drag_through(start, &[(-50.0, -20.0), (-50.0, -40.0)], &mut show);
    let end = UiPoint::new(start.x - 50.0, start.y - 40.0);
    let (time, value) = Graph::new(rect, range).to_curve(end);
    assert!(value > range.max);
    assert_eq!(curve.keys[1], CurveKey::new(time, value));
}

/// The graph takes no more width than there is, however narrow.
#[test]
fn the_editor_fits_a_narrow_inspector() {
    let mut h = InspectorHarness::new();
    h.size = UiSize::new(40.0, 200.0);
    let mut curve = Curve::linear(0.0, 1.0);
    h.idle(1, &mut |ui, _| ui.curve(&mut curve, Number::step(KEY_STEP)));
    let rect = h.rect(":graph");
    assert!(rect.width() <= 40.0, "{rect:?}");
}
