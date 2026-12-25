//! Scripted input: compiles an input script into the events each coming frame
//! delivers.

use calyx_remote_protocol::{
    CoordSpace, ErrorKind, InputEventSpec, ModifiersSpec, PointerButtonSpec,
};

use super::runtime::{CommandError, CommandResult, PendingOp, RemoteRuntime, ResponseSlot};

impl RemoteRuntime {
    /// Schedules `events` over the coming frames and answers once they have
    /// all been delivered. `space_rect` gives the rect, in egui points, that
    /// the normalized coordinates of a space cover, or why the host has none;
    /// it is never asked for [`CoordSpace::Window`], whose coordinates are
    /// egui points already.
    pub fn inject_input(
        &mut self,
        slot: &ResponseSlot,
        events: &[InputEventSpec],
        space_rect: impl Fn(CoordSpace) -> Result<egui::Rect, CommandError>,
    ) -> CommandResult {
        let buckets = compile_input_events(events, space_rect)?;
        let done_at_hook = self.schedule_events(buckets);
        self.pending.push(PendingOp::InputDrain {
            slot: *slot,
            done_at_hook,
        });
        Ok(None)
    }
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
    space_rect: impl Fn(CoordSpace) -> Result<egui::Rect, CommandError>,
) -> Result<Vec<Vec<egui::Event>>, CommandError> {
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

    fn too_long(frames: usize) -> CommandError {
        (
            ErrorKind::BadRequest,
            format!("input script spans {frames} frames; the limit is {MAX_SCHEDULE_FRAMES}"),
        )
    }

    fn bucket(
        buckets: &mut Vec<Vec<egui::Event>>,
        index: usize,
    ) -> Result<&mut Vec<egui::Event>, CommandError> {
        if index >= MAX_SCHEDULE_FRAMES {
            return Err(too_long(index.saturating_add(1)));
        }
        if buckets.len() <= index {
            buckets.resize_with(index + 1, Vec::new);
        }
        Ok(&mut buckets[index])
    }

    let resolve_pos = |x: f32, y: f32, space: CoordSpace| -> Result<egui::Pos2, CommandError> {
        if space == CoordSpace::Window {
            return Ok(egui::pos2(x, y));
        }
        let rect = space_rect(space)?;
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
            InputEventSpec::KeyPress {
                key,
                hold_frames,
                modifiers,
            } => {
                let key = parse_key(key)?;
                let hold = hold_frames.unwrap_or(1).max(1) as usize;
                let release = cursor.saturating_add(hold);
                bucket(&mut buckets, cursor)?.push(key_event(key, true, modifiers));
                bucket(&mut buckets, release)?.push(key_event(key, false, modifiers));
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

fn parse_key(name: &str) -> Result<egui::Key, CommandError> {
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
