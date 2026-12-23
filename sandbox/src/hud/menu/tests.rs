use super::*;

#[test]
fn buttons_fit_the_view_and_do_not_overlap() {
    for (width, height) in [
        (1280.0, 720.0),
        (960.0, 540.0),
        (2560.0, 1440.0),
        (640.0, 480.0),
    ] {
        for screen in [
            MenuScreen::MainMenu,
            MenuScreen::Lobby,
            MenuScreen::GameOver,
        ] {
            let buttons = menu_buttons(screen, width, height);
            assert_eq!(buttons.len(), 2);
            let primary: Vec<_> = buttons.iter().filter(|b| b.primary).collect();
            assert_eq!(primary.len(), 1);
            assert_eq!(primary[0].action, screen.primary());
            for b in &buttons {
                assert!(b.x >= 0.0 && b.y >= 0.0, "{screen:?} {b:?}");
                assert!(
                    b.x + b.w <= width && b.y + b.h <= height,
                    "{screen:?} {b:?}"
                );
            }
            let (a, b) = (buttons[0], buttons[1]);
            let apart = a.x + a.w < b.x || b.x + b.w < a.x || a.y + a.h < b.y || b.y + b.h < a.y;
            assert!(apart, "{screen:?} buttons overlap");
        }
    }
}
