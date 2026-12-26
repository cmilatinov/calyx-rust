use super::*;

fn failed() -> eframe::Result<()> {
    Err(eframe::Error::AppCreation("no mailbox".into()))
}

#[test]
fn the_editor_asks_for_mailbox_first() {
    let mut modes = Vec::new();
    let result = start_with_mailbox((), |configuration, app| {
        modes.push(configuration.present_mode);
        app.take();
        Ok(())
    });
    assert!(result.is_ok());
    assert_eq!(modes, [PresentMode::Mailbox]);
}

#[test]
fn a_gpu_without_mailbox_starts_with_vertical_sync() {
    let mut modes = Vec::new();
    let result = start_with_mailbox((), |configuration, app| {
        modes.push(configuration.present_mode);
        if configuration.present_mode == PresentMode::Mailbox {
            return failed();
        }
        app.take();
        Ok(())
    });
    assert!(result.is_ok());
    assert_eq!(modes, [PresentMode::Mailbox, PresentMode::Fifo]);
}

/// An error of the running editor must not open it a second time.
#[test]
fn an_editor_that_had_started_does_not_start_again() {
    let mut starts = 0;
    let result = start_with_mailbox((), |_, app| {
        starts += 1;
        app.take();
        failed()
    });
    assert!(result.is_err());
    assert_eq!(starts, 1);
}
