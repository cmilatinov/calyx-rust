use super::*;

#[test]
fn merging_a_patch_keeps_the_fields_the_other_leaves_out() {
    let mut patch = StylePatch::default().gap(4.0).clip(true);
    patch.merge_from(StylePatch::default().gap(8.0));
    assert_eq!(patch, StylePatch::default().gap(8.0).clip(true));
}

#[test]
fn applying_a_patch_sets_only_its_fields() {
    let mut style = Style::default();
    let patch = StylePatch::default().gap(8.0);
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
fn numbers_colors_and_lengths_in_one_unit_blend_while_the_rest_switches_at_once() {
    let from = Style {
        max_width: UiLength::Px(20.0),
        ..Default::default()
    };
    let to = Style {
        width: UiLength::Px(10.0),
        max_width: UiLength::Px(10.0),
        align_items: AlignItems::End,
        gap: 10.0,
        text_color: UiColor::BLACK,
        ..Default::default()
    };
    let half = Style {
        width: UiLength::Px(10.0),
        max_width: UiLength::Px(15.0),
        align_items: AlignItems::End,
        gap: 5.0,
        text_color: UiColor::rgba(128, 128, 128, 255),
        ..from.clone()
    };
    assert_eq!(Style::lerp(&from, &to, 0.5), half);
    assert_eq!(Style::lerp(&from, &to, 1.0), to);
}

#[test]
fn a_color_keeps_its_hue_while_it_fades_in_or_out() {
    let gold = UiColor::rgba(240, 180, 60, 200);
    let faint = UiColor::rgba(240, 180, 60, 50);
    assert_eq!(UiColor::TRANSPARENT.lerp(gold, 0.25), faint);
    assert_eq!(gold.lerp(UiColor::TRANSPARENT, 0.75), faint);
    assert_eq!(UiColor::TRANSPARENT.lerp(gold, 0.0).a, 0);
    assert_eq!(gold.lerp(UiColor::TRANSPARENT, 1.0).a, 0);
    let clear = UiColor::TRANSPARENT;
    assert_eq!(clear.lerp(clear, 0.5), clear);
}
