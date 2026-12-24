//! Input: focusing the Game tab and injecting scripted input events.

use calyx_engine::remote::ResponseSlot;
use calyx_remote_protocol::{CoordSpace, ErrorKind, InputEventSpec};

use super::CommandResult;
use crate::panel::PanelId;
use crate::remote::runtime::EditorRemote;
use crate::EditorAppState;

impl EditorAppState {
    pub(super) fn remote_focus_game(&mut self, grab: bool) -> CommandResult {
        self.session.focus_panel(PanelId::Game);
        self.session.cursor_grabbed = grab;
        Ok(Some(serde_json::Value::Null))
    }
}

/// Schedules `events` over the coming frames and answers once they have all
/// been delivered. Normalized coordinates cover the image of the Game or
/// Viewport panel, as last drawn. A `headless` editor gives input to the
/// game only.
pub(super) fn inject_input(
    remote: &mut EditorRemote,
    headless: bool,
    slot: &ResponseSlot,
    events: &[InputEventSpec],
) -> CommandResult {
    let (game, viewport) = (remote.last_game_rect, remote.last_viewport_rect);
    remote.runtime.inject_input(slot, events, |space| {
        if headless && space == CoordSpace::Viewport {
            return Err((
                ErrorKind::Unsupported,
                "a headless editor gives all input to the game; use the game or window space"
                    .to_string(),
            ));
        }
        let rect = match space {
            CoordSpace::Viewport => viewport,
            CoordSpace::Game | CoordSpace::Window => game,
        };
        rect.ok_or_else(|| {
            (
                ErrorKind::BadRequest,
                format!(
                    "{space:?} panel rect unknown; focus the tab (e.g. focus_game) and wait a frame first"
                ),
            )
        })
    })
}

#[cfg(test)]
mod tests;
