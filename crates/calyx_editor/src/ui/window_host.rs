//! The host of the whole window. One UI of the library draws the editor. The views of the
//! scene and the game take their input from egui, and paint the gizmo and the game's HUD
//! between the panels and the dialogs, popovers and tooltips that lie over everything.

use calyx_engine::ui::{UiFrame, UiHost, UiInput};
use egui::{Event, Id, InputState, LayerId, Order, Sense, UiBuilder};

use super::{build_frame, has_focus, input, to_egui_rect, Held, Icons, Screen};
use crate::EditorAppState;

/// Draws one [`Screen`] over the whole window. That screen can hold others and give
/// them their places.
#[derive(Default)]
pub struct WindowHost {
    host: UiHost,
    /// Where the views of the scene and the game are. The pointer is theirs there, unless
    /// a press that began on the screen holds it.
    pub views: Vec<egui::Rect>,
    /// The lines between the panels, which take the pointer from the edges of the views
    /// beside them.
    pub grips: Vec<egui::Rect>,
    icons: Option<Icons>,
    /// Whether a dialog or a popover is open. It alone gets input then.
    is_covered: bool,
    /// Whether the press that closed one may still go on. egui gave it to the
    /// [cover](cover), so the screen would not get the rest of it, such as the release that
    /// ends a right click beside a menu.
    closing_press: bool,
    /// The input kept from egui until the end of the pass.
    held: Option<Box<InputState>>,
}

impl WindowHost {
    /// Draws `screen` and lets it act. Call this before the views take their input,
    /// and [`Self::end`] after them, also after anything else that reads egui's input.
    ///
    /// While a dialog or a popover is open, every key and the pointer go to it, and egui
    /// has none of them until [`Self::end`]. Otherwise the views lie over the
    /// screen, which gets the pointer where none is, and until the end of a press that
    /// began on it. It gets the keyboard after such a press, until the next one elsewhere.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        screen: &mut impl Screen,
        state: &mut EditorAppState,
    ) -> UiFrame {
        let window = ctx.screen_rect();
        let floating = LayerId::new(Order::Foreground, Id::new("window_host_floating"));
        let was_covered = self.is_covered;
        let under = background_ui(ctx);
        let everywhere = Sense::click_and_drag();
        let response = under.interact(window, Id::new("window_host_input"), everywhere);
        for (index, view) in self.views.iter().enumerate() {
            // egui gives a press on a button also to what senses drags under it, which is
            // this and not the frame.
            under.interact(*view, Id::new(("window_host_view", index)), everywhere);
        }
        let grips = (0..self.grips.len()).filter_map(|index| ctx.read_response(grip_id(index)));
        let response = grips.fold(response, |all, grip| all | grip);
        let focus_request = screen.take_focus_request();
        let closing_press = std::mem::take(&mut self.closing_press) && {
            let pointer = ctx.input(|input| input.pointer.latest_pos());
            let is_there = |pointer| !self.views.iter().any(|view| view.contains(pointer));
            pointer.is_some_and(is_there)
        };
        let (ui_input, held) = if was_covered {
            cover(ctx, floating, window);
            let input = UiInput {
                focus_request,
                ..UiHost::input(ctx)
            };
            (input, Held::default())
        } else {
            let gamepad = state.session.game.resources.input.gamepad();
            input(&response, gamepad, focus_request, closing_press)
        };
        let takes_keys = was_covered || has_focus(&response);
        let takes_pointer = was_covered || closing_press || has_pointer(&response);
        let frame = build_frame(&mut self.host, ctx, window, ui_input, held, screen, state);
        self.is_covered = frame.dialog.is_some();
        let is_down = ctx.input(|input| input.pointer.any_down());
        self.closing_press = !self.is_covered && (was_covered || closing_press && is_down);
        if was_covered && !self.is_covered && frame.focused().is_some() {
            // The library gave focus back to where it was, and the keys go with it.
            response.request_focus();
        }
        state.view.typing_in_ui |= takes_keys && frame.captured_keyboard;
        if takes_pointer {
            UiHost::show_cursor(ctx, frame.cursor);
        }

        let icons = self.icons.get_or_insert_with(|| Icons::load(ctx));
        let painter = ctx.layer_painter(LayerId::background());
        let over = ctx.layer_painter(floating);
        self.host
            .paint_in_layers(&painter, &over, window, &frame, |key| {
                super::image(icons, screen, key, state)
            });
        if was_covered || self.is_covered {
            self.held = Some(Box::new(withhold_input(ctx)));
        }
        screen.update(&frame, state);
        frame
    }

    /// Whether a dialog or a popover is open.
    pub fn is_covered(&self) -> bool {
        self.is_covered
    }

    /// Gives egui back the input that [`Self::show`] kept from it, which the next pass
    /// goes on from.
    pub fn end(&mut self, ctx: &egui::Context) {
        if let Some(held) = self.held.take() {
            ctx.input_mut(|input| *input = *held);
        }
        // Egui gives the pointer to what was added last, so these come after the views.
        let over_views = background_ui(ctx);
        for (index, grip) in self.grips.iter().enumerate() {
            over_views.interact(*grip, grip_id(index), Sense::click_and_drag());
        }
    }
}

/// The rectangle of the element `id` of `frame` in egui's points.
pub fn element_rect(frame: &UiFrame, id: &str) -> Option<egui::Rect> {
    let node = frame.layout.find(&id.into())?;
    Some(to_egui_rect(node.rect.scaled(node.scale)))
}

fn background_ui(ctx: &egui::Context) -> egui::Ui {
    let place = UiBuilder::new()
        .layer_id(LayerId::background())
        .max_rect(ctx.screen_rect());
    egui::Ui::new(ctx.clone(), Id::new("window_host"), place)
}

fn grip_id(index: usize) -> Id {
    Id::new("window_host_grip").with(index)
}

/// Lays an egui area over the window, so that no widget under it is hovered, pressed or
/// focused.
fn cover(ctx: &egui::Context, layer: LayerId, window: egui::Rect) {
    ctx.memory_mut(|memory| memory.set_modal_layer(layer));
    egui::Area::new(layer.id)
        .order(layer.order)
        .fixed_pos(window.min)
        .constrain(false)
        .show(ctx, |ui| {
            ui.allocate_response(window.size(), Sense::click_and_drag())
        });
    ctx.move_to_top(layer);
}

/// Takes the pointer and the keyboard out of the input of `ctx`, for code that reads
/// them from there. Returns the input as it was.
fn withhold_input(ctx: &egui::Context) -> InputState {
    ctx.input_mut(|input| {
        let whole = input.clone();
        input.pointer = Default::default();
        input.raw_scroll_delta = egui::Vec2::ZERO;
        input.smooth_scroll_delta = egui::Vec2::ZERO;
        input.modifiers = Default::default();
        input.keys_down.clear();
        input
            .events
            .retain(|event| matches!(event, Event::Screenshot { .. } | Event::WindowFocused(_)));
        whole
    })
}

/// Whether the pointer is over the element of `response` or holds a press that began
/// there.
fn has_pointer(response: &egui::Response) -> bool {
    response.hovered() || response.is_pointer_button_down_on()
}

#[cfg(test)]
mod tests;
