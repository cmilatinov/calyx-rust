use super::Panel;
use crate::{icons, EditorAppState};
use calyx_engine::context::GameContext;
use calyx_engine::math::fit_aspect;
use calyx_engine::scene::SceneHud;
use calyx_engine::ui::{UiCursor, UiHost};
use egui::emath::GuiRounding;
use egui::{
    Color32, EventFilter, Key, Modifiers, Painter, PointerButton, Rect, Response, Sense, TextureId,
    Ui,
};
use re_ui::Icon;

/// Where the editor's storage keeps whether the game is muted.
const MUTED_KEY: &str = "game muted";

/// Whether the game was muted when the editor last closed.
pub(crate) fn stored_mute(storage: Option<&dyn eframe::Storage>) -> bool {
    storage.and_then(|storage| storage.get_string(MUTED_KEY)) == Some(true.to_string())
}

pub(crate) fn store_mute(storage: &mut dyn eframe::Storage, muted: bool) {
    storage.set_string(MUTED_KEY, muted.to_string());
}

#[derive(Default)]
pub struct PanelGame {
    hud: SceneHud,
    /// Whether a HUD element took Escape in this frame's HUD, so that it
    /// leaves the element and not the game.
    hud_captured_escape: bool,
}

impl Panel for PanelGame {
    fn icon(&self) -> Option<&'static Icon> {
        Some(&icons::GAMEPAD)
    }

    fn ui(&mut self, ui: &mut Ui, state: &mut EditorAppState) {
        egui::Frame {
            fill: ui.style().visuals.panel_fill,
            ..Default::default()
        }
        .show(ui, |ui| {
            self.action_bar(ui, state);
            let res = self.viewport(ui, state);
            self.viewport_input(ui, state, res);
        });
    }
}

impl PanelGame {
    fn action_bar(&self, ui: &mut Ui, app_state: &mut EditorAppState) {
        let padding = 5.0;
        ui.add_space(padding);
        ui.horizontal(|ui| {
            ui.add_space(padding);
            egui::ComboBox::from_label("Aspect Ratio")
                .selected_text(aspect_label(app_state.view.game_aspect))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut app_state.view.game_aspect, None, "None");
                    ui.selectable_value(&mut app_state.view.game_aspect, Some((4, 3)), "4:3");
                    ui.selectable_value(&mut app_state.view.game_aspect, Some((16, 9)), "16:9");
                    ui.selectable_value(&mut app_state.view.game_aspect, Some((21, 9)), "21:9");
                });
            ui.toggle_value(&mut app_state.session.game.audio.muted, "Mute")
                .on_hover_text("Silence the game. Previews of audio clips are still heard.");
        });
        ui.add_space(-ui.style().spacing.item_spacing.y + padding);
    }

    fn viewport(&mut self, ui: &mut Ui, app_state: &mut EditorAppState) -> Response {
        let texture_id = app_state.view.game_renderer.scene_ui_texture_id();
        let response = game_image(ui, texture_id, app_state.view.game_aspect);
        // The texture was rendered from the scene before this frame's
        // update, so the HUD reads the same state and occupies the image. Its
        // clicks reach this frame's game update, which runs after the panels.
        self.hud_captured_escape = show_hud(
            &mut self.hud,
            &mut app_state.session.game,
            ui.painter(),
            response.rect,
            app_state.session.cursor_grabbed,
        );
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
/// and hands what it reports to the next game update. The HUD gets the keys and
/// the gamepad only while the game holds input focus, so typing in another panel
/// does not edit a HUD text field. Returns whether a HUD element took Escape.
pub(crate) fn show_hud(
    hud: &mut SceneHud,
    game: &mut GameContext,
    painter: &Painter,
    rect: Rect,
    game_focused: bool,
) -> bool {
    let input = game.resources.input.hud_input(painter.ctx(), game_focused);
    let events = hud.paint(game.scenes.simulation_scene(), painter, rect, input);
    let captured_escape = events.keyboard_captured || events.focus_keys_captured;
    game.resources.input.set_hud_events(events);
    captured_escape
}

/// Shows the HUD's cursor while the pointer is on the game view or holds a press
/// that began there. The HUD also sees the pointer while it is over a panel or a
/// popup that covers the game.
fn show_hud_cursor(view: &Response, cursor: Option<UiCursor>) {
    if view.hovered() || view.is_pointer_button_down_on() {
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

/// The image, HUD and gameplay input share this rect, including when an
/// aspect ratio leaves bars around it. A justified `Image` widget's response
/// covers the surrounding cell instead of just the image it paints.
fn game_image(ui: &mut Ui, texture: Option<TextureId>, aspect: Option<(u32, u32)>) -> Response {
    let (id, available) = ui.allocate_space(ui.available_size());
    let size = match aspect {
        Some((width, height)) => fit_aspect(width as f32 / height as f32, available.size()).into(),
        None => available.size(),
    };
    let rect =
        Rect::from_center_size(available.center(), size).round_to_pixels(ui.pixels_per_point());
    if let Some(texture) = texture {
        ui.painter().image(
            texture,
            rect,
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    ui.interact(rect, id, Sense::click_and_drag())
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
