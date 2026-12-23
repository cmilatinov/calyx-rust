use super::*;

#[test]
fn merging_a_patch_keeps_the_fields_the_other_leaves_out() {
    let mut patch = StylePatch::default().gap(4.0).clip(true);
    patch.merge_from(StylePatch::default().gap(8.0));
    assert_eq!(patch, StylePatch::default().gap(8.0).clip(true));
}

#[test]
fn applying_a_patch_sets_only_its_fields_and_no_negative_duration() {
    let mut style = Style::default();
    let patch = StylePatch::default().gap(8.0).transition_duration(-1.0);
    patch.apply_to(&mut style);
    assert_eq!(
        style,
        Style {
            gap: 8.0,
            ..Default::default()
        }
    );
}

#[test]
fn numbers_and_colors_blend_while_lengths_and_enums_switch_at_the_end() {
    let from = Style::default();
    let to = Style {
        width: UiLength::Px(10.0),
        align_items: AlignItems::End,
        gap: 10.0,
        text_color: UiColor::BLACK,
        ..Default::default()
    };
    let half = Style {
        gap: 5.0,
        text_color: UiColor::rgba(128, 128, 128, 255),
        ..from.clone()
    };
    assert_eq!(Style::lerp(&from, &to, 0.5), half);
    assert_eq!(Style::lerp(&from, &to, 1.0), to);
}
