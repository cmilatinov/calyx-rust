use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};

use calyx_ui::{
    render_commands, Element, PaintCommand, Theme, UiContext, UiCursor, UiFrame, UiInput, UiPoint,
    UiRect, UiRuntime, UiSize,
};

use crate::backend::{egui_keyboard_events, is_undo_shortcut, EguiUiBackend, FontSet};

/// How many frames the step of the animations is the mean of.
const EVEN_FRAMES: usize = 30;
/// The longest time between two frames, in seconds, that counts for that mean. A
/// longer one is a pause.
const LONGEST_GAP: f32 = 0.1;

/// What an image of the UI paints in one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiImage {
    /// Paint the image with this texture.
    Texture(egui::TextureId),
    /// The texture is still loading: skip the image this frame.
    Loading,
}

/// The retained state of one UI, painted with egui.
///
/// Its owner builds the elements every frame with the context of
/// [`ui_context_painted_by`](crate::ui_context_painted_by), hands them to
/// [`UiHost::frame`] with the frame's input, and then calls [`UiHost::paint`].
/// The owner also has the textures: the host asks it for the texture of each
/// image key. It keeps no [`Element`] between frames.
#[derive(Default)]
pub struct UiHost {
    runtime: UiRuntime,
    fonts: FontSet,
    images_loading: bool,
    /// The times between the last frames, in seconds, without the pauses.
    gaps: VecDeque<f32>,
    step: f32,
}

impl UiHost {
    /// A host that paints text in the fonts of `fonts`. Its owner builds the elements with the
    /// context of [`ui_context_with_fonts`](crate::ui_context_with_fonts) for the same ones.
    pub fn with_fonts(fonts: FontSet) -> Self {
        Self {
            fonts,
            ..Default::default()
        }
    }

    /// Lays out `root` over `viewport` and gives it `input`.
    ///
    /// Its animations move on by [`UiHost::step`], and not by the input's own
    /// `delta_time`. With vertical sync the program can prepare several frames
    /// right after each other and then wait, while the screen shows them at even
    /// times.
    pub fn frame(
        &mut self,
        root: &Element,
        ui: &UiContext,
        viewport: UiRect,
        input: UiInput,
        theme: &Theme,
    ) -> UiFrame {
        let input = self.start_frame(input);
        self.runtime.frame(root, ui, viewport, input, theme)
    }

    /// [`Self::frame`] for the UI that `build` makes with the context it is given. See
    /// [`UiRuntime::build_frame`].
    pub fn build_frame(
        &mut self,
        ui: &UiContext,
        viewport: UiRect,
        input: UiInput,
        theme: &Theme,
        build: impl FnMut(&UiContext) -> Element,
    ) -> UiFrame {
        let input = self.start_frame(input);
        self.runtime.build_frame(ui, viewport, input, theme, build)
    }

    /// `input` with the step of the animations in place of the time since the last
    /// frame.
    fn start_frame(&mut self, input: UiInput) -> UiInput {
        self.images_loading = false;
        self.step = self.even_step(input.delta_time);
        UiInput {
            delta_time: self.step,
            ..input
        }
    }

    /// How far the last frame moved the animations on, in seconds: the
    /// mean time between the last 30 frames. After a pause of more than 0.1
    /// seconds it is the whole pause, which the mean leaves out. An owner that
    /// animates something itself keeps in step with this.
    pub fn step(&self) -> f32 {
        self.step
    }

    fn even_step(&mut self, gap: f32) -> f32 {
        if gap > LONGEST_GAP {
            return gap;
        }
        if self.gaps.len() == EVEN_FRAMES {
            self.gaps.pop_front();
        }
        self.gaps.push_back(gap.max(0.0));
        self.gaps.iter().sum::<f32>() / self.gaps.len() as f32
    }

    /// Paints `frame` with `painter` inside `rect`, in egui points, the viewport
    /// it was laid out for. Text copied or cut from a text field goes to the
    /// clipboard of the painter's egui context. An undo or redo shortcut that a text
    /// field took is taken out of that context's input, so that nothing else acts
    /// on it.
    ///
    /// `image` gives the texture of an image key, and is asked once for each key
    /// in the frame. While one is loading the host asks for a repaint.
    pub fn paint(
        &mut self,
        painter: &egui::Painter,
        rect: egui::Rect,
        frame: &UiFrame,
        image: impl FnMut(&str) -> UiImage,
    ) {
        self.paint_parts(&[(painter, &frame.paint_commands)], rect, frame, image);
    }

    /// [`Self::paint`] with a painter of its own for the dialogs, popovers and tooltips,
    /// so that they can lie over something egui paints between the two.
    pub fn paint_in_layers(
        &mut self,
        painter: &egui::Painter,
        floating: &egui::Painter,
        rect: egui::Rect,
        frame: &UiFrame,
        image: impl FnMut(&str) -> UiImage,
    ) {
        let (under, over) = frame.paint_commands.split_at(frame.floating);
        self.paint_parts(&[(painter, under), (floating, over)], rect, frame, image);
    }

    /// Paints each part of the commands of `frame` with its painter.
    fn paint_parts(
        &mut self,
        parts: &[(&egui::Painter, &[PaintCommand])],
        rect: egui::Rect,
        frame: &UiFrame,
        mut image: impl FnMut(&str) -> UiImage,
    ) {
        let ctx = parts[0].0.ctx();
        if let Some(text) = &frame.copied_text {
            ctx.copy_text(text.clone());
        }
        if frame.captured_undo() {
            ctx.input_mut(|input| {
                input.events.retain(|event| !is_undo_shortcut(event));
            });
        }
        let mut images = HashMap::new();
        for command in &frame.paint_commands {
            if let PaintCommand::Image { texture, .. } = command {
                images
                    .entry(texture.as_str())
                    .or_insert_with(|| image(texture));
            }
        }
        self.images_loading = images.values().any(|image| *image == UiImage::Loading);
        if self.images_loading {
            // Skip the images still loading, and paint again once they are in.
            ctx.request_repaint();
        }
        let is_loading = |command: &PaintCommand| {
            matches!(command, PaintCommand::Image { texture, .. }
                if images.get(texture.as_str()) == Some(&UiImage::Loading))
        };
        let viewport = UiRect::from_min_size(
            UiPoint::new(rect.min.x, rect.min.y),
            UiSize::new(rect.width(), rect.height()),
        );
        for (painter, commands) in parts {
            let commands = if self.images_loading {
                let loaded = commands.iter().filter(|command| !is_loading(command));
                Cow::Owned(loaded.cloned().collect())
            } else {
                Cow::Borrowed(*commands)
            };
            render_commands(
                &mut EguiUiBackend::with_fonts(&painter.with_clip_rect(rect), self.fonts),
                viewport,
                ctx.pixels_per_point(),
                &commands,
                |key| match images.get(key) {
                    Some(UiImage::Texture(id)) => *id,
                    _ => egui::TextureId::default(),
                },
            );
        }
    }

    /// Whether the last [`UiHost::paint`] left out images that were still
    /// loading.
    pub fn images_loading(&self) -> bool {
        self.images_loading
    }

    /// Shows `cursor`, the [`UiFrame::cursor`] of a frame, in `ctx`'s current pass.
    /// `None` leaves the cursor as it is, and so does a pass that hides it with
    /// [`egui::CursorIcon::None`].
    pub fn show_cursor(ctx: &egui::Context, cursor: Option<UiCursor>) {
        let Some(cursor) = cursor else {
            return;
        };
        ctx.output_mut(|output| {
            if output.cursor_icon != egui::CursorIcon::None {
                output.cursor_icon = to_egui_cursor(cursor);
            }
        });
    }

    /// The pointer input in `ctx`'s current pass: the latest pointer
    /// position, whether the primary button is down or ended a double-click,
    /// whether the secondary button and Shift are down, whether the window lost the
    /// focus, and the wheel's movement.
    pub fn pointer_input(ctx: &egui::Context) -> UiInput {
        ctx.input(|input| UiInput {
            pointer_position: input
                .pointer
                .latest_pos()
                .map(|position| UiPoint::new(position.x, position.y)),
            pointer_down: input.pointer.primary_down(),
            secondary_down: input.pointer.secondary_down(),
            pointer_cancelled: input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::WindowFocused(false))),
            shift_down: input.modifiers.shift,
            double_clicked: input
                .pointer
                .button_double_clicked(egui::PointerButton::Primary),
            scroll: input.smooth_scroll_delta.y,
            delta_time: input.stable_dt,
            ..Default::default()
        })
    }

    /// The input in `ctx`'s current pass: [`Self::pointer_input`] and
    /// the pass's key presses, typed text and copy, cut, select-all,
    /// undo and redo shortcuts. It holds no gamepad.
    pub fn input(ctx: &egui::Context) -> UiInput {
        UiInput {
            keyboard: ctx.input(egui_keyboard_events),
            ..Self::pointer_input(ctx)
        }
    }
}

fn to_egui_cursor(cursor: UiCursor) -> egui::CursorIcon {
    match cursor {
        UiCursor::Arrow => egui::CursorIcon::Default,
        UiCursor::Hand => egui::CursorIcon::PointingHand,
        UiCursor::Text => egui::CursorIcon::Text,
        UiCursor::ResizeHorizontal => egui::CursorIcon::ResizeHorizontal,
        UiCursor::ResizeVertical => egui::CursorIcon::ResizeVertical,
        UiCursor::Grab => egui::CursorIcon::Grab,
        UiCursor::Grabbing => egui::CursorIcon::Grabbing,
        UiCursor::NotAllowed => egui::CursorIcon::NotAllowed,
    }
}

#[cfg(test)]
mod tests;
