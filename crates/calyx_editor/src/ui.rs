//! The editor's own UI, made with the engine's UI library.
//!
//! A [`Screen`] is a part of the editor, such as a panel or a dialog. It builds its
//! elements from the editor's state every frame, reads what the user did by the ids
//! of the elements, and changes the state after drawing. It does not know who hosts
//! it: [`WindowHost`] draws one over the whole window, which can hold others, and
//! [`PanelHost`] draws one inside an egui panel.
//!
//! What a screen asks the editor to do is an [`EditorAction`](crate::actions::EditorAction).
//! It hands it to [`EditorAppState::request`].

use calyx_engine::ui::{
    ui_context_painted_by, Element, FocusRequest, Theme, UiContext, UiFrame, UiHost, UiImage,
    UiInput, UiPoint, UiRect, UiSize,
};
use egui::{EventFilter, Sense};

use crate::EditorAppState;

pub use self::icons::Icons;
pub use self::window_host::{element_rect, WindowHost};

mod icons;
pub mod theme;
mod window_host;

/// A part of the editor that the engine's UI library draws.
///
/// The ids of its elements start with the screen's name, such as `console/clear`, as
/// several screens share one host.
pub trait Screen {
    /// Its elements, which fill the space the host gives it. It can run more than once
    /// in a frame.
    fn build(&self, ui: &UiContext, theme: &Theme, state: &EditorAppState) -> Element;

    /// Carries out what the user did in the frame.
    fn update(&mut self, frame: &UiFrame, state: &mut EditorAppState);

    /// The texture of an image key that is no icon, such as a thumbnail's.
    fn image(&mut self, _key: &str, _state: &mut EditorAppState) -> Option<UiImage> {
        None
    }

    /// Where the screen wants keyboard focus to go in the next frame, if it wants that.
    fn take_focus_request(&mut self) -> Option<FocusRequest> {
        None
    }
}

/// Draws one [`Screen`] inside an egui panel.
#[derive(Default)]
pub struct PanelHost {
    host: UiHost,
    icons: Option<Icons>,
}

impl PanelHost {
    /// Draws `screen` over all of `ui` and lets it act.
    ///
    /// The screen gets the pointer while nothing covers the panel, and until the end of
    /// a press that began in it. It gets the keyboard after such a press, until the user
    /// presses somewhere else.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        screen: &mut impl Screen,
        state: &mut EditorAppState,
    ) {
        let rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        let ctx = ui.ctx().clone();
        let input = input(&response, screen.take_focus_request());
        let frame = build_frame(&mut self.host, &ctx, rect, input, screen, state);
        state.view.typing_in_ui |= response.has_focus() && frame.captured_keyboard;
        if response.hovered() || response.is_pointer_button_down_on() {
            UiHost::show_cursor(&ctx, frame.cursor);
        }
        let icons = self.icons.get_or_insert_with(|| Icons::load(&ctx));
        self.host.paint(ui.painter(), rect, &frame, |key| {
            image(icons, screen, key, state)
        });
        screen.update(&frame, state);
    }
}

/// A frame of `screen` over `rect` with `input`.
fn build_frame(
    host: &mut UiHost,
    ctx: &egui::Context,
    rect: egui::Rect,
    input: UiInput,
    screen: &mut impl Screen,
    state: &EditorAppState,
) -> UiFrame {
    let theme = theme::theme();
    let viewport = UiRect::from_min_size(
        UiPoint::new(rect.min.x, rect.min.y),
        UiSize::new(rect.width(), rect.height()),
    );
    let context = ui_context_painted_by(ctx).with_theme(&theme, viewport.size());

    host.build_frame(&context, viewport, input, &theme, |context| {
        screen.build(context, &theme, state)
    })
}

/// The texture of the image `key`: an icon, or else one of `screen`.
fn image(
    icons: &Icons,
    screen: &mut impl Screen,
    key: &str,
    state: &mut EditorAppState,
) -> UiImage {
    let icon = icons.texture(key).map(UiImage::Texture);
    icon.or_else(|| screen.image(key, state))
        .unwrap_or_else(|| {
            log::warn!("The editor has no image {key}");
            UiImage::Texture(egui::TextureId::default())
        })
}

pub fn to_egui_rect(rect: UiRect) -> egui::Rect {
    let point = |point: UiPoint| egui::pos2(point.x, point.y);
    egui::Rect::from_min_max(point(rect.min), point(rect.max))
}

/// The part of the input in egui's current pass that belongs to the panel of
/// `response`. Its elements lose focus when something else in egui takes it, and
/// `focus_request` takes it back.
fn input(response: &egui::Response, focus_request: Option<FocusRequest>) -> UiInput {
    let ctx = &response.ctx;
    let is_asked = matches!(focus_request, Some(FocusRequest::Focus(_)));
    if (response.is_pointer_button_down_on() || is_asked) && !response.has_focus() {
        response.request_focus();
    }
    let mut input = UiInput {
        focus_request,
        ..UiHost::pointer_input(ctx)
    };
    if response.has_focus() {
        // The panel moves focus between its own elements.
        let every_key = EventFilter {
            tab: true,
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
        };
        ctx.memory_mut(|memory| memory.set_focus_lock_filter(response.id, every_key));
        input.keyboard = UiHost::input(ctx).keyboard;
    } else if response.lost_focus() {
        input.focus_request = Some(FocusRequest::Clear);
    }
    // A press that began here goes on outside the panel, and its release still counts.
    let holds_press = response.is_pointer_button_down_on()
        || response.clicked()
        || response.secondary_clicked()
        || response.drag_stopped();
    if !response.hovered() && !holds_press {
        input.pointer_position = None;
        input.pointer_down = false;
        input.secondary_down = false;
        input.double_clicked = false;
        input.scroll = 0.0;
    }
    input
}

#[cfg(test)]
mod tests;
