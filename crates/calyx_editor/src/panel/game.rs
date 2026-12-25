//! The game view: the image the game's camera renders, its HUD, and when the game holds the
//! input.
//!
//! The UI library draws the toolbar and the image. An egui response in the place of the
//! image takes the input, which the game reads through
//! [`Input`](calyx_engine::input::Input).

use super::Panel;
use crate::ui::theme::{name_list, picker, toggle_tool, toolbar};
use crate::ui::{element_rect, to_egui_rect, Screen};
use crate::EditorAppState;
use calyx_engine::context::GameContext;
use calyx_engine::math::fit_aspect;
use calyx_engine::scene::SceneHud;
use calyx_engine::ui::{
    column, custom_paint, text, Element, PaintCommand, Theme, UiColor, UiContext, UiCursor,
    UiFrame, UiHost, UiImage, UiInput, UiLength, UiPoint, UiRect,
};
use egui::emath::GuiRounding;
use egui::{EventFilter, Key, Modifiers, Painter, PointerButton, Rect, Response, Sense, Ui};

/// Where the editor's storage keeps whether the game is muted.
const MUTED_KEY: &str = "game muted";

/// Whether the game was muted when the editor last closed.
pub(crate) fn stored_mute(storage: Option<&dyn eframe::Storage>) -> bool {
    storage.and_then(|storage| storage.get_string(MUTED_KEY)) == Some(true.to_string())
}

pub(crate) fn store_mute(storage: &mut dyn eframe::Storage, muted: bool) {
    storage.set_string(MUTED_KEY, muted.to_string());
}

const VIEW: &str = "game/view";
const IMAGE: &str = "game/image";
const ASPECT: &str = "game/aspect";
const ASPECT_LIST: &str = "game/aspect-list";
const MUTE: &str = "game/mute";

/// The aspect ratios to choose from.
const ASPECTS: [Option<(u32, u32)>; 4] = [None, Some((4, 3)), Some((16, 9)), Some((21, 9))];

#[derive(Default)]
pub struct PanelGame {
    /// Whether the list of aspect ratios is open.
    choosing_aspect: bool,
    hud: SceneHud,
    /// Whether a HUD element took Escape in this frame's HUD, so that it
    /// leaves the element and not the game.
    hud_captured_escape: bool,
}

impl Panel for PanelGame {
    fn screen(&self) -> Option<&dyn Screen> {
        Some(self)
    }

    fn screen_mut(&mut self) -> Option<&mut dyn Screen> {
        Some(self)
    }

    fn egui_place(&self, frame: &UiFrame) -> Option<Rect> {
        element_rect(frame, VIEW)
    }

    fn ui(&mut self, ui: &mut Ui, state: &mut EditorAppState) {
        let response = self.viewport(ui, state);
        self.viewport_input(ui, state, response);
    }
}

impl Screen for PanelGame {
    fn build(&self, ui: &UiContext, theme: &Theme, state: &EditorAppState) -> Element {
        let aspect = state.view.game_aspect;
        let list = self.choosing_aspect.then(|| {
            let names = ASPECTS.map(aspect_label);
            name_list(ui, ASPECT_LIST, names, &aspect_label(aspect))
        });
        let aspect_picker = picker(theme, "Aspect", &aspect_label(aspect))
            .id(ASPECT)
            .children(list);
        let is_muted = state.session.game.audio.muted;
        let mute = toggle_tool(theme, if is_muted { "muted" } else { "sound" }, is_muted)
            .id(MUTE)
            .tooltip(text(
                "Mute the game. Previews of audio clips are still heard.",
            ));
        column()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .children([
                toolbar(theme).children([aspect_picker, mute]),
                game_image(aspect, ui.pixels_per_point()),
            ])
    }

    fn update(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        if frame.clicked(ASPECT) {
            self.choosing_aspect = true;
        }
        if let Some(name) = frame.picked(ASPECT_LIST) {
            let mut aspects = ASPECTS.into_iter();
            if let Some(aspect) = aspects.find(|aspect| aspect_label(*aspect) == name) {
                state.view.game_aspect = aspect;
            }
        }
        if frame.close_requested(ASPECT_LIST) {
            self.choosing_aspect = false;
        }
        if frame.clicked(MUTE) {
            let muted = &mut state.session.game.audio.muted;
            *muted = !*muted;
        }
    }

    fn image(&mut self, key: &str, state: &mut EditorAppState) -> Option<UiImage> {
        let texture = || state.view.game_renderer.scene_ui_texture_id();
        (key == IMAGE).then(|| texture().map_or(UiImage::Loading, UiImage::Texture))
    }
}

impl PanelGame {
    fn viewport(&mut self, ui: &mut Ui, app_state: &mut EditorAppState) -> Response {
        let response = game_response(ui, app_state.view.game_aspect);
        let is_focused = app_state.session.cursor_grabbed;
        let game = &mut app_state.session.game;
        let mut input = game.resources.input.hud_input(ui.ctx(), is_focused);
        if !has_pointer(&response) {
            input = without_pointer(input);
        }
        // The texture was rendered from the scene before this frame's
        // update, so the HUD reads the same state and occupies the image. Its
        // clicks reach this frame's game update, which runs after the panels.
        let painter = ui.painter();
        self.hud_captured_escape = show_hud(&mut self.hud, game, painter, response.rect, input);
        show_hud_cursor(&response, self.hud.cursor());
        response
    }

    fn viewport_input(&mut self, ui: &mut Ui, app_state: &mut EditorAppState, res: Response) {
        let primary_pressed =
            ui.input(|input| input.pointer.button_pressed(PointerButton::Primary));
        let primary_pressed_on_viewport = res.hovered() && primary_pressed;
        let escape_pressed = !self.hud_captured_escape
            && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
        app_state.session.cursor_grabbed = cursor_grabbed_after_input(
            app_state.session.cursor_grabbed,
            primary_pressed_on_viewport,
            primary_pressed,
            escape_pressed,
        );
        if primary_pressed_on_viewport {
            res.request_focus();
        }
        if app_state.session.cursor_grabbed {
            hold_egui_focus(&res);
        }
        app_state.view.game_size = res.rect.size();
        app_state.view.game_response = Some(res);
    }
}

/// Paints the HUD of the scene the editor shows over the game view at `rect`,
/// and hands what `input` does to it to the next game update. Returns whether a HUD
/// element took Escape.
pub(crate) fn show_hud(
    hud: &mut SceneHud,
    game: &mut GameContext,
    painter: &Painter,
    rect: Rect,
    input: UiInput,
) -> bool {
    let events = hud.paint(game.scenes.simulation_scene(), painter, rect, input);
    let captured_escape = events.keyboard_captured || events.focus_keys_captured;
    game.resources.input.set_hud_events(events);
    captured_escape
}

/// Whether the pointer is on the game view and not in use elsewhere, or holds a press that
/// began there or ends one. While the user drags a tab over the view, it is not.
fn has_pointer(view: &Response) -> bool {
    view.hovered() || view.is_pointer_button_down_on() || view.drag_stopped()
}

fn without_pointer(input: UiInput) -> UiInput {
    UiInput {
        pointer_position: None,
        pointer_down: false,
        secondary_down: false,
        double_clicked: false,
        scroll: 0.0,
        ..input
    }
}

/// Shows the HUD's cursor while the pointer is the game view's.
fn show_hud_cursor(view: &Response, cursor: Option<UiCursor>) {
    if has_pointer(view) {
        UiHost::show_cursor(&view.ctx, cursor);
    }
}

fn aspect_label(aspect: Option<(u32, u32)>) -> String {
    match aspect {
        Some((width, height)) => {
            let divisor = num::integer::gcd(width, height).max(1);
            match (width / divisor, height / divisor) {
                (7, 3) => "21:9".into(),
                (width, height) => format!("{width}:{height}"),
            }
        }
        None => "None".into(),
    }
}

/// The part of `room` that the image, the HUD and the game's input share. An aspect ratio
/// leaves bars around it.
fn image_rect(room: Rect, aspect: Option<(u32, u32)>, pixels_per_point: f32) -> Rect {
    let size = match aspect {
        Some((width, height)) => fit_aspect(width as f32 / height as f32, room.size()).into(),
        None => room.size(),
    };
    Rect::from_center_size(room.center(), size).round_to_pixels(pixels_per_point)
}

/// The game's image in the space the toolbar leaves.
fn game_image(aspect: Option<(u32, u32)>, pixels_per_point: f32) -> Element {
    let paint = move |room: UiRect| {
        let rect = image_rect(to_egui_rect(room), aspect, pixels_per_point);
        vec![PaintCommand::Image {
            rect: UiRect {
                min: UiPoint::new(rect.min.x, rect.min.y),
                max: UiPoint::new(rect.max.x, rect.max.y),
            },
            texture: IMAGE.to_owned(),
            tint: UiColor::WHITE,
            radius: Default::default(),
        }]
    };
    custom_paint(paint)
        .id(VIEW)
        .tab_stop(false)
        .width(UiLength::Fill)
        .height(UiLength::Fill)
}

/// The input over the [`game_image`] that fills `ui`, without the bars around it.
fn game_response(ui: &Ui, aspect: Option<(u32, u32)>) -> Response {
    let rect = image_rect(ui.max_rect(), aspect, ui.pixels_per_point());
    ui.interact(rect, ui.id().with(VIEW), Sense::click_and_drag())
}

/// Keeps egui's focus on the game view, so Tab and the arrow keys act in the
/// game and its HUD and do not also move egui's focus to another panel.
fn hold_egui_focus(res: &Response) {
    if !res.has_focus() {
        res.request_focus();
    }
    res.ctx.memory_mut(|memory| {
        memory.set_focus_lock_filter(
            res.id,
            EventFilter {
                tab: true,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: false,
            },
        );
    });
}

fn cursor_grabbed_after_input(
    was_grabbed: bool,
    primary_pressed_on_viewport: bool,
    primary_pressed: bool,
    escape_pressed: bool,
) -> bool {
    if primary_pressed_on_viewport {
        return true;
    }
    if primary_pressed || escape_pressed {
        return false;
    }
    was_grabbed
}

#[cfg(test)]
mod tests;
