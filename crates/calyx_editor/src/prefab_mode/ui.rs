//! What prefab mode keeps from running, and closing the window with an unsaved prefab.

use super::PrefabPrompt;
use crate::session::EditorSession;

/// Why the actions on scene files cannot run while a prefab is open.
pub(crate) const CLOSE_PREFAB_FIRST: &str = "Close the prefab to return to the scene first";
/// Why play is refused while a prefab is open.
pub(crate) const PLAY_IN_PREFAB_MODE: &str = "Close the prefab to play the scene";

/// Keeps the window open while the open prefab has unsaved changes, and
/// asks the user about them instead.
pub(crate) fn intercept_close_with_unsaved_prefab(
    ctx: &egui::Context,
    session: &mut EditorSession,
) {
    let close_requested = ctx.input(|input| input.viewport().close_requested());
    if !close_requested
        || session.prefab_mode.close_confirmed
        || !session.prefab_mode.is_open()
        || !session.is_scene_dirty()
    {
        return;
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
    session.prefab_mode.prompt = Some(PrefabPrompt::Quit);
}
