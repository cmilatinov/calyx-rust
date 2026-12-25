//! The look of the editor, for the pages that show what it uses.

use calyx_ui::{ColorRole, ColorRoles, Corners, Spacing, StateLook, Theme, UiColor};

pub fn editor_theme() -> Theme {
    let text = UiColor::rgba(232, 234, 231, 255);
    let muted_text = UiColor::rgba(163, 169, 164, 255);
    let field = UiColor::rgba(39, 42, 40, 255);
    let accent = UiColor::rgba(147, 207, 142, 255);
    // Disabled widgets have it as their border, so it stands out less than `border`.
    let quiet = field;
    let selected = UiColor::rgba(44, 59, 44, 255);
    let mut theme = Theme::new(ColorRoles {
        surface: ColorRole::new(UiColor::rgba(30, 32, 31, 255), text),
        muted: ColorRole::new(quiet, muted_text),
        field: ColorRole::new(field, text),
        primary: ColorRole::new(accent, UiColor::rgba(18, 32, 15, 255)),
        secondary: ColorRole::new(field, text),
        border: UiColor::rgba(45, 48, 46, 255),
        ring: accent,
        ..Default::default()
    });
    // They stand out less than the selected row.
    let row = |background| StateLook::new(background, text, UiColor::TRANSPARENT);
    theme.list_row.hovered = row(field);
    theme.list_row.focused = row(field);
    theme.list_row.pressed = row(UiColor::rgba(45, 48, 46, 255));
    theme.list_row.selected.background = selected;
    theme.buttons.choice.selected.background = selected;
    theme.text.display.size = 24.0;
    theme.text.title.size = 16.0;
    theme.text.body.size = 13.0;
    theme.text.label.size = 13.0;
    theme.text.label.font = theme.text.body.font;
    theme.text.caption.size = 12.0;
    theme.spacing = Spacing {
        xs: 2.0,
        sm: 5.0,
        md: 8.0,
        lg: 12.0,
        xl: 16.0,
    };
    theme.corners = Corners {
        sm: 4.0,
        md: 8.0,
        lg: 10.0,
    };
    theme
}
