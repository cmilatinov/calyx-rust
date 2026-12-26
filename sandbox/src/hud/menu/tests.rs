use super::*;
use calyx_engine::ui::{standalone_ui_context, UiPoint};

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

#[test]
fn buttons_stay_inside_the_frame_of_their_panel() {
    for (width, height) in [
        (1280.0, 720.0),
        (709.0, 399.0),
        (500.0, 281.0),
        (640.0, 480.0),
        (400.0, 600.0),
    ] {
        for (screen, panel) in [
            (MenuScreen::MainMenu, main_menu_panel(width, height)),
            (MenuScreen::Lobby, lobby_panel(width, height)),
        ] {
            for button in menu_buttons(screen, width, height) {
                assert!(
                    button.x > panel.x && button.x + button.w < panel.x + panel.w,
                    "{screen:?} at {width}x{height}: {button:?}"
                );
            }
        }
    }
}

#[test]
fn title_plates_hold_their_whole_title() {
    let ui = standalone_ui_context();
    for (width, height) in [(1280.0, 720.0), (1920.0, 1080.0), (640.0, 480.0)] {
        let u = unit(height);
        for (panel, title) in [
            (main_menu_panel(width, height), "TANK ARENA"),
            (lobby_panel(width, height), "LOBBY"),
            (
                main_menu_panel(width, height),
                "A LONGER TITLE THAN TANK ARENA",
            ),
        ] {
            let mut p = Painter::at(UiPoint::new(0.0, 0.0));
            titled_panel(&mut p, &ui, &panel, title, u);
            // The panel's two bevels, then the plate's edge, its fill and the title.
            let [_, _, PaintCommand::FillPolygon { points, .. }, _, PaintCommand::Text(label)] =
                p.commands.as_slice()
            else {
                panic!("unexpected commands: {:?}", p.commands);
            };
            // The flat top edge runs between the plate's pointed ends.
            let flat = points[1].x - points[0].x;
            let text = ui.measure_text(label.font, label.font_size, title).width;
            assert_eq!(label.text, title);
            assert_eq!(label.max_width, None);
            assert!(text <= flat, "{title} at {width}x{height}: {text} > {flat}");
        }
    }
}

#[test]
fn volume_sliders_fit_under_the_buttons_in_the_panel() {
    for (width, height) in [(1280.0, 720.0), (2560.0, 1440.0), (640.0, 480.0)] {
        let panel = main_menu_panel(width, height);
        let u = unit(height);
        assert!(panel.y - 86.0 * u * 0.48 >= 0.0 && panel.y + panel.h <= height);
        let buttons = menu_buttons(MenuScreen::MainMenu, width, height);
        let mut above = buttons.iter().map(|b| b.y + b.h).fold(0.0, f32::max);
        for (slider, row) in volume_rows(width, height) {
            assert!(row.y >= above - 0.01, "{slider:?} at {width}x{height}");
            above = row.y + row.h;
        }
        assert!(above <= panel.y + panel.h);
    }
}
