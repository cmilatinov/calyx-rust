//! The host of the whole window. One UI of the library draws the editor's frame, and
//! egui draws the panels that are not moved to it yet between that frame and the
//! dialogs, popovers and tooltips that lie over everything.

use calyx_engine::ui::{UiFrame, UiHost, UiInput};
use egui::{Event, Id, InputState, LayerId, Order, Sense, UiBuilder};

use super::{build_frame, input, to_egui_rect, Icons, Screen};
use crate::EditorAppState;

/// Draws one [`Screen`] over the whole window. That screen can hold others and give
/// them their places.
#[derive(Default)]
pub struct WindowHost {
    host: UiHost,
    /// Where egui draws its panels. The pointer is theirs there, unless a press that
    /// began on the screen holds it.
    pub panels: Vec<egui::Rect>,
    /// Whether the screen holds a press.
    is_pressed: bool,
    icons: Option<Icons>,
    /// Whether a dialog or a popover is open. It alone gets input then.
    is_covered: bool,
    /// The input kept from egui until the end of the pass.
    held: Option<Box<InputState>>,
}

impl WindowHost {
    /// Draws `screen` and lets it act. Call this before egui draws its panels, and
    /// [`Self::end`] after them, also after anything else that reads egui's input.
    ///
    /// While a dialog or a popover is open, every key and the pointer go to it, and egui
    /// has none of them until [`Self::end`]. Otherwise the screen gets the input that
    /// [`PanelHost`](super::PanelHost) would give it: egui's panels and popups lie over it.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        screen: &mut impl Screen,
        state: &mut EditorAppState,
    ) -> UiFrame {
        let window = ctx.screen_rect();
        let floating = LayerId::new(Order::Foreground, Id::new("window_host_floating"));
        let was_covered = self.is_covered;
        let under = egui::Ui::new(
            ctx.clone(),
            Id::new("window_host"),
            UiBuilder::new()
                .layer_id(LayerId::background())
                .max_rect(window),
        );
        let pointer = ctx.input(|input| input.pointer.latest_pos());
        let is_over_panel = pointer.is_some_and(|pointer| {
            let mut panels = self.panels.iter();
            panels.any(|panel| panel.contains(pointer))
        });
        // egui gives a drag to whatever senses one, also when a button lies over it.
        let sense = if is_over_panel && !self.is_pressed {
            Sense::focusable_noninteractive()
        } else {
            Sense::click_and_drag()
        };
        let response = under.interact(window, Id::new("window_host_input"), sense);
        self.is_pressed = response.is_pointer_button_down_on();
        let focus_request = screen.take_focus_request();
        let ui_input = if was_covered {
            cover(ctx, floating, window);
            UiInput {
                focus_request,
                ..UiHost::input(ctx)
            }
        } else {
            input(&response, focus_request)
        };
        let takes_keys = was_covered || response.has_focus();
        let takes_pointer = was_covered || has_pointer(&response);
        let frame = build_frame(&mut self.host, ctx, window, ui_input, screen, state);
        self.is_covered = frame.dialog.is_some();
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
    }
}

/// The rectangle of the element `id` of `frame` in egui's points, for an egui panel that
/// is drawn there.
pub fn element_rect(frame: &UiFrame, id: &str) -> Option<egui::Rect> {
    let node = frame.layout.find(&id.into())?;
    Some(to_egui_rect(node.rect.scaled(node.scale)))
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
