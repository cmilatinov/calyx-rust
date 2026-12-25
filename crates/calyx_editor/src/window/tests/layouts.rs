//! The dock and its layouts in the whole window.

use super::*;

fn open_panels(test: &Test) -> Vec<PanelId> {
    test.state.view.layouts.dock().panels()
}

fn shown_by_egui(test: &mut Test) -> Vec<Rect> {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 800.0))),
        ..Default::default()
    };
    let _ = test.ctx.clone().run(raw, |ctx| {
        test.window.show(ctx, &mut test.state, 0);
        test.window.end_frame(ctx);
    });
    test.window.host.panels.clone()
}

#[test]
fn the_top_bar_s_menu_chooses_a_layout_and_opens_a_closed_panel() {
    let mut test = Test::new();
    test.click("dock/close/Animator");
    assert!(!open_panels(&test).contains(&PanelId::Animator));
    assert_eq!(test.state.view.layouts.chosen(), None);

    test.click("layout/menu");
    test.click("layout/panel/Animator");
    assert!(open_panels(&test).contains(&PanelId::Animator));

    test.click("layout/choose/Default");
    assert_eq!(test.state.view.layouts.chosen(), Some("Default"));
    // The list fades out.
    for _ in 0..30 {
        test.pass(vec![]);
    }
    assert!(!test.shows("layout/list"));
}

#[test]
fn a_panel_that_asks_for_focus_shows_also_when_it_was_closed() {
    let mut test = Test::new();
    test.click("dock/close/Game");
    assert!(!open_panels(&test).contains(&PanelId::Game));

    test.state.session.focus_panel(PanelId::Game);
    let places = shown_by_egui(&mut test);
    test.pass(vec![]);
    let frame = test.frame.as_ref().unwrap();
    let game = crate::dock::view::body_rect(frame, PanelId::Game);
    assert!(places.contains(&game.expect("the game shows")));
}
