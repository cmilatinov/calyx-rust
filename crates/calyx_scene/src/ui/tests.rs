use super::HudFontRegistration;
use crate::reflect::type_registry::TypeRegistry;

#[test]
fn the_fonts_registered_last_are_the_huds() {
    let mut types = TypeRegistry::default();
    assert_eq!(types.hud_fonts(), None);
    for files in [[&b"first"[..]; 4], [&b"last"[..]; 4]] {
        types.register_hud_fonts(files);
    }
    assert_eq!(types.hud_fonts(), Some([&b"last"[..]; 4]));
}
