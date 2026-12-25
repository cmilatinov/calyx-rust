use super::{in_menu_order, MenuEntry};
use uuid::Uuid;

#[test]
fn the_menu_lists_uncategorised_components_first_then_each_category() {
    let entry = |name, category| MenuEntry {
        type_uuid: Uuid::new_v4(),
        name,
        category,
    };
    let post = Some("Post Processing");
    let entries = vec![
        entry("Bloom", post),
        entry("Camera", None),
        entry("Agent", Some("Navigation")),
        entry("Global Post Process Volume", post),
        entry("Animator", None),
        entry("Tone Mapping", post),
    ];
    let ordered = in_menu_order(entries);
    let ordered: Vec<_> = ordered.iter().map(|it| (it.category, it.name)).collect();
    assert_eq!(
        ordered,
        [
            (None, "Animator"),
            (None, "Camera"),
            (Some("Navigation"), "Agent"),
            (post, "Bloom"),
            (post, "Global Post Process Volume"),
            (post, "Tone Mapping"),
        ]
    );
}
