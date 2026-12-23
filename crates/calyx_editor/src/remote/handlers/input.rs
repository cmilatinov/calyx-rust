//! Input: focusing the Game tab and injecting scripted input events.

use calyx_remote_protocol::{
    CoordSpace, ErrorKind, InputEventSpec, ModifiersSpec, PointerButtonSpec,
};

use super::CommandResult;
use crate::panel::PanelId;
use crate::remote::runtime::{PendingOp, RemoteRuntime, ResponseSlot};
use crate::EditorApp;

impl EditorApp {
    pub(super) fn remote_focus_game(&mut self, grab: bool) -> CommandResult {
        self.state.session.focus_panel(PanelId::Game);
        self.state.session.cursor_grabbed = grab;
        Ok(Some(serde_json::Value::Null))
    }
}

/// Schedules `events` over the coming frames and answers once they have all
/// been delivered.
pub(super) fn inject_input(
    runtime: &mut RemoteRuntime,
    slot: &ResponseSlot,
    events: Vec<InputEventSpec>,
) -> CommandResult {
    let buckets = compile_input_events(&events, runtime)?;
    let done_at_hook = runtime.schedule_events(buckets);
    runtime.pending.push(PendingOp::InputDrain {
        slot: ResponseSlot { ..*slot },
        done_at_hook,
    });
    Ok(None)
}

/// Compiles an input script into per-frame egui event buckets. Bucket `i` is
/// delivered `i + 1` frames from now.
///
/// Pointer events take a frame each, as a real mouse delivers them: one the
/// script places on a frame that already holds a pointer event moves to the
/// next free frame, and the cursor follows it. egui ends a drag on a release
/// before looking at the motion of that frame, and never starts one in the
/// frame of the press, so a press, moves and release sharing frames would
/// reach the game as no drag at all. For the same reason a release comes one
/// frame after the move to its position.
fn compile_input_events(
    events: &[InputEventSpec],
    runtime: &RemoteRuntime,
) -> Result<Vec<Vec<egui::Event>>, (ErrorKind, String)> {
    let mut buckets: Vec<Vec<egui::Event>> = Vec::new();
    let mut cursor = 0usize;
    // The last frame that holds a pointer event.
    let mut pointer_frame: Option<usize> = None;

    /// Moves `cursor` to the first frame after `pointer_frame` and returns it.
    fn pointer_slot(cursor: &mut usize, pointer_frame: Option<usize>) -> usize {
        if let Some(last) = pointer_frame {
            *cursor = (*cursor).max(last.saturating_add(1));
        }
        *cursor
    }

    /// One bucket is allocated per frame the script spans, so an unbounded
    /// wait or hold would allocate billions of vectors on the main thread.
    const MAX_SCHEDULE_FRAMES: usize = 36_000; // ten minutes at 60 fps

    fn too_long(frames: usize) -> (ErrorKind, String) {
        (
            ErrorKind::BadRequest,
            format!("input script spans {frames} frames; the limit is {MAX_SCHEDULE_FRAMES}"),
        )
    }

    fn bucket(
        buckets: &mut Vec<Vec<egui::Event>>,
        index: usize,
    ) -> Result<&mut Vec<egui::Event>, (ErrorKind, String)> {
        if index >= MAX_SCHEDULE_FRAMES {
            return Err(too_long(index.saturating_add(1)));
        }
        if buckets.len() <= index {
            buckets.resize_with(index + 1, Vec::new);
        }
        Ok(&mut buckets[index])
    }

    let resolve_pos = |x: f32,
                       y: f32,
                       space: CoordSpace|
     -> Result<egui::Pos2, (ErrorKind, String)> {
        let rect = match space {
            CoordSpace::Window => return Ok(egui::pos2(x, y)),
            CoordSpace::Game => runtime.last_game_rect,
            CoordSpace::Viewport => runtime.last_viewport_rect,
        };
        let Some(rect) = rect else {
            return Err((
                ErrorKind::BadRequest,
                format!(
                    "{space:?} panel rect unknown; focus the tab (e.g. focus_game) and wait a frame first"
                ),
            ));
        };
        Ok(egui::pos2(
            rect.left() + x * rect.width(),
            rect.top() + y * rect.height(),
        ))
    };

    for event in events {
        match event {
            InputEventSpec::KeyDown { key, modifiers } => {
                let key = parse_key(key)?;
                bucket(&mut buckets, cursor)?.push(key_event(key, true, modifiers));
            }
            InputEventSpec::KeyUp { key, modifiers } => {
                let key = parse_key(key)?;
                bucket(&mut buckets, cursor)?.push(key_event(key, false, modifiers));
            }
            InputEventSpec::KeyPress { key, hold_frames } => {
                let key = parse_key(key)?;
                let hold = hold_frames.unwrap_or(1).max(1) as usize;
                let release = cursor.saturating_add(hold);
                bucket(&mut buckets, cursor)?.push(key_event(key, true, &None));
                bucket(&mut buckets, release)?.push(key_event(key, false, &None));
            }
            InputEventSpec::Text { text } => {
                bucket(&mut buckets, cursor)?.push(egui::Event::Text(text.clone()));
            }
            InputEventSpec::PointerMove { x, y, space } => {
                let pos = resolve_pos(*x, *y, *space)?;
                let frame = pointer_slot(&mut cursor, pointer_frame);
                bucket(&mut buckets, frame)?.push(egui::Event::PointerMoved(pos));
                pointer_frame = Some(frame);
            }
            InputEventSpec::PointerDown {
                x,
                y,
                button,
                space,
            } => {
                let pos = resolve_pos(*x, *y, *space)?;
                let frame = pointer_slot(&mut cursor, pointer_frame);
                let events = bucket(&mut buckets, frame)?;
                events.push(egui::Event::PointerMoved(pos));
                events.push(pointer_button_event(pos, *button, true));
                pointer_frame = Some(frame);
            }
            InputEventSpec::PointerUp {
                x,
                y,
                button,
                space,
            } => {
                let pos = resolve_pos(*x, *y, *space)?;
                let frame = pointer_slot(&mut cursor, pointer_frame);
                let release = frame.saturating_add(1);
                bucket(&mut buckets, frame)?.push(egui::Event::PointerMoved(pos));
                bucket(&mut buckets, release)?.push(pointer_button_event(pos, *button, false));
                pointer_frame = Some(release);
            }
            InputEventSpec::Click {
                x,
                y,
                button,
                space,
            } => {
                let pos = resolve_pos(*x, *y, *space)?;
                let frame = pointer_slot(&mut cursor, pointer_frame);
                let release = frame.saturating_add(1);
                let events = bucket(&mut buckets, frame)?;
                events.push(egui::Event::PointerMoved(pos));
                events.push(pointer_button_event(pos, *button, true));
                bucket(&mut buckets, release)?.push(pointer_button_event(pos, *button, false));
                pointer_frame = Some(release);
            }
            InputEventSpec::Scroll { dx, dy } => {
                bucket(&mut buckets, cursor)?.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(*dx, *dy),
                    modifiers: egui::Modifiers::default(),
                });
            }
            InputEventSpec::Wait { frames } => {
                cursor = cursor.saturating_add(*frames as usize);
                if cursor > MAX_SCHEDULE_FRAMES {
                    return Err(too_long(cursor));
                }
            }
        }
    }

    // A trailing wait should still delay the inject_input response.
    if buckets.len() < cursor {
        buckets.resize_with(cursor, Vec::new);
    }
    Ok(buckets)
}

fn parse_key(name: &str) -> Result<egui::Key, (ErrorKind, String)> {
    egui::Key::from_name(name).ok_or_else(|| {
        (
            ErrorKind::BadRequest,
            format!("unknown key {name:?}; use egui key names like \"W\" or \"Space\""),
        )
    })
}

fn key_event(key: egui::Key, pressed: bool, modifiers: &Option<ModifiersSpec>) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: modifiers.map(egui_modifiers).unwrap_or_default(),
    }
}

fn egui_modifiers(modifiers: ModifiersSpec) -> egui::Modifiers {
    egui::Modifiers {
        alt: modifiers.alt,
        ctrl: modifiers.ctrl,
        shift: modifiers.shift,
        mac_cmd: false,
        command: modifiers.ctrl,
    }
}

fn pointer_button_event(pos: egui::Pos2, button: PointerButtonSpec, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: match button {
            PointerButtonSpec::Primary => egui::PointerButton::Primary,
            PointerButtonSpec::Secondary => egui::PointerButton::Secondary,
            PointerButtonSpec::Middle => egui::PointerButton::Middle,
        },
        pressed,
        modifiers: egui::Modifiers::default(),
    }
}

#[cfg(test)]
mod tests;
