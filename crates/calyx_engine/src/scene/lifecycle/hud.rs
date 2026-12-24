use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use egui::epaint;

use self::textures::{HudImage, HudTextures, RendererTextures};
use crate::component::ComponentReadContext;
use crate::scene::Scene;
use crate::ui::{
    container, egui_keyboard_events, render_commands, stack, EguiUiBackend, Element, HudEvents,
    PaintCommand, PointerEvents, Theme, UiContext, UiFrame, UiInput, UiLength, UiPoint, UiRect,
    UiRuntime, UiSize,
};

mod textures;

impl Scene {
    /// Builds the HUD of every [`ComponentHud`](crate::component::ComponentHud)
    /// in the scene, each in its own theme, stacked over `viewport`, skipping
    /// the components the scene holds disabled. Returns `None` when no component draws
    /// anything.
    pub fn build_hud(&self, ui: &UiContext, viewport: UiRect) -> Option<Element> {
        crate::profile_scope!("HUD build");
        let registry = self.registries().components();
        let layers: Vec<Element> = registry
            .components_with_hud()
            .flat_map(|(type_uuid, hook)| {
                let prototype = registry.component(type_uuid);
                crate::profile_scope!("HUD hook", super::hook_label(self.registries(), type_uuid));
                // Only the objects holding the component are asked, not
                // every object of the scene.
                let objects = match prototype {
                    Some(prototype) => self.objects_holding(prototype.component_type_id()),
                    None => self.objects().collect(),
                };
                objects
                    .iter()
                    .filter(|&&game_object| self.runs_hooks(game_object, prototype))
                    .filter_map(|&game_object| {
                        let ctx = ComponentReadContext {
                            registries: self.registries(),
                            scene: self,
                            game_object,
                        };
                        hook.build_hud(ctx, ui, viewport)
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        if layers.is_empty() {
            return None;
        }
        Some(
            stack()
                .id("scene-hud")
                .width(UiLength::Px(viewport.width()))
                .height(UiLength::Px(viewport.height()))
                .pointer_events(PointerEvents::None)
                .children(layers),
        )
    }
}

/// Retained runtime UI state for painting a scene's HUD over a game view.
///
/// The player and the editor's Game panel each own one and call
/// [`SceneHud::paint`] once per frame, after the scene update. They hand the
/// events it returns to the next update through
/// [`InputState::set_hud_events`](crate::input::InputState::set_hud_events),
/// where update hooks read them with
/// [`Input::hud_clicked`](crate::input::Input::hud_clicked),
/// [`Input::hud_pointer_events`](crate::input::Input::hud_pointer_events),
/// [`Input::hud_text`](crate::input::Input::hud_text) and
/// [`Input::hud_slider`](crate::input::Input::hud_slider).
///
/// It keeps no [`Element`] between frames: an element holds a widget whose
/// code can live in the plugin that built it, and the editor can unload that
/// plugin between two frames. An element that animates as it leaves is painted
/// from its last paint commands, which are data.
///
/// It does keep the textures its image widgets paint. [`image(key)`](crate::ui::image) names
/// a texture asset by its canonical name, the path under an asset root
/// without the extension such as `"engine/textures/red"`, or by its asset id. The
/// texture loads in the background the first time the key is painted, so the
/// image paints nothing until it is ready, and is then registered with the
/// egui renderer once. A key that names no texture paints the built-in
/// missing texture and logs one warning.
#[derive(Default)]
pub struct SceneHud {
    runtime: UiRuntime,
    /// The theme around the components' HUDs, which each have their own.
    theme: Theme,
    textures: HudTextures,
    images_loading: bool,
}

impl SceneHud {
    /// Lays out the scene's HUD for `viewport`, or returns `None` when the
    /// scene has none and nothing of the last one is still leaving.
    pub fn frame(&mut self, scene: &Scene, viewport: UiRect, input: UiInput) -> Option<UiFrame> {
        self.frame_in(&UiContext::default(), scene, viewport, input)
    }

    /// Lays out the scene's HUD, measuring text with `ui`.
    fn frame_in(
        &mut self,
        ui: &UiContext,
        scene: &Scene,
        viewport: UiRect,
        input: UiInput,
    ) -> Option<UiFrame> {
        let Some(root) = scene.build_hud(ui, viewport) else {
            // Everything left the tree, such as a dialog that was all there was.
            let nothing = container();
            let frame = self
                .runtime
                .frame(&nothing, ui, viewport, input, &self.theme);
            return (!frame.paint_commands.is_empty()).then_some(frame);
        };
        Some(self.runtime.frame(&root, ui, viewport, input, &self.theme))
    }

    /// Registers the HUD's image textures with `renderer`, the renderer that
    /// paints `painter`'s output, instead of the window's. A host that paints
    /// the HUD into its own egui pass, such as an offscreen capture, sets it
    /// before the first [`SceneHud::paint`].
    pub fn set_renderer(&mut self, renderer: Arc<epaint::mutex::RwLock<egui_wgpu::Renderer>>) {
        self.textures
            .set_backend(Box::new(RendererTextures(renderer)));
    }

    /// Paints the scene's HUD with `painter` inside `rect`, in egui points,
    /// and returns what the frame hands the next update, such as the HUD
    /// elements clicked and the text fields edited in this frame.
    ///
    /// Image widgets paint the texture their key names; see [`SceneHud`].
    /// Text copied or cut from a text field goes to the clipboard of the
    /// painter's egui context.
    /// Unless [`SceneHud::set_renderer`] gave another, the textures are
    /// registered with the window's renderer, the scene's render context's.
    pub fn paint(
        &mut self,
        scene: &Scene,
        painter: &egui::Painter,
        rect: egui::Rect,
        input: UiInput,
    ) -> HudEvents {
        crate::profile_scope!("HUD");
        let viewport = UiRect::from_min_size(
            UiPoint::new(rect.min.x, rect.min.y),
            UiSize::new(rect.width(), rect.height()),
        );
        let ui = UiContext::painted_by(painter.ctx());
        self.images_loading = false;
        let Some(frame) = self.frame_in(&ui, scene, viewport, input) else {
            return HudEvents::default();
        };
        if let Some(text) = &frame.copied_text {
            painter.ctx().copy_text(text.clone());
        }
        let images = self.images(scene, &frame.paint_commands);
        self.images_loading = images.values().any(|image| *image == HudImage::Loading);
        let commands = if self.images_loading {
            // Skip the images still loading, and paint again once they are in.
            painter.ctx().request_repaint();
            Cow::Owned(
                frame
                    .paint_commands
                    .iter()
                    .filter(|command| {
                        !matches!(command, PaintCommand::Image { texture, .. }
                            if images.get(texture.as_str()) == Some(&HudImage::Loading))
                    })
                    .cloned()
                    .collect(),
            )
        } else {
            Cow::Borrowed(frame.paint_commands.as_slice())
        };
        let painter = painter.with_clip_rect(rect);
        render_commands(
            &mut EguiUiBackend::new(&painter),
            viewport,
            painter.ctx().pixels_per_point(),
            &commands,
            |key| match images.get(key) {
                Some(HudImage::Texture(id)) => *id,
                _ => egui::TextureId::default(),
            },
        );
        frame.hud_events()
    }

    /// Whether the last [`SceneHud::paint`] left out images that were still
    /// loading.
    pub fn images_loading(&self) -> bool {
        self.images_loading
    }

    /// The texture each image key in `commands` paints in this frame.
    fn images<'a>(
        &mut self,
        scene: &Scene,
        commands: &'a [PaintCommand],
    ) -> HashMap<&'a str, HudImage> {
        let registries = scene.registries();
        let render_context = registries.render_context();
        if !self.textures.has_backend() && !render_context.is_headless() {
            self.textures
                .set_backend(Box::new(RendererTextures(render_context.renderer())));
        }
        let assets = registries.assets();
        self.textures.begin_frame(assets);
        let mut images = HashMap::new();
        for command in commands {
            if let PaintCommand::Image { texture, .. } = command {
                images.entry(texture.as_str()).or_insert_with(|| {
                    self.textures
                        .image(assets, render_context.device(), texture)
                });
            }
        }
        images
    }

    /// The HUD's pointer input in `ctx`'s current pass: the latest pointer
    /// position, whether the primary button is down or ended a double-click,
    /// and the wheel's movement.
    pub fn pointer_input(ctx: &egui::Context) -> UiInput {
        ctx.input(|input| UiInput {
            pointer_position: input
                .pointer
                .latest_pos()
                .map(|position| UiPoint::new(position.x, position.y)),
            pointer_down: input.pointer.primary_down(),
            double_clicked: input
                .pointer
                .button_double_clicked(egui::PointerButton::Primary),
            scroll: input.smooth_scroll_delta.y,
            delta_time: input.stable_dt,
            ..Default::default()
        })
    }

    /// The HUD's input in `ctx`'s current pass: [`Self::pointer_input`] and
    /// the pass's key presses, typed text and copy, cut and select-all
    /// shortcuts. A host gets both through
    /// [`InputState::hud_input`](crate::input::InputState::hud_input), which adds
    /// the gamepad and what the game asked of keyboard focus.
    pub fn input(ctx: &egui::Context) -> UiInput {
        UiInput {
            keyboard: ctx.input(egui_keyboard_events),
            ..Self::pointer_input(ctx)
        }
    }
}

#[cfg(test)]
mod tests;
