use std::sync::Arc;

use egui::epaint;

use self::textures::HudTextures;
use crate::component::ComponentReadContext;
use crate::scene::Scene;
use crate::ui::{
    container, stack, standalone_ui_context, ui_context_with_fonts, Element, FontSet, HudEvents,
    PointerEvents, RendererTextures, Theme, UiContext, UiCursor, UiFrame, UiHost, UiInput,
    UiLength, UiPoint, UiRect, UiSize,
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
/// code can live in the plugin that built it, and a reload can replace that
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
pub struct SceneHud {
    host: UiHost,
    /// The theme around the components' HUDs, which each have their own.
    theme: Theme,
    textures: HudTextures,
    cursor: Option<UiCursor>,
}

impl Default for SceneHud {
    fn default() -> Self {
        Self {
            host: UiHost::with_fonts(FontSet::Project),
            theme: Default::default(),
            textures: Default::default(),
            cursor: None,
        }
    }
}

impl SceneHud {
    /// Lays out the scene's HUD for `viewport`, or returns `None` when the
    /// scene has none and nothing of the last one is still leaving. It is not
    /// painted, so its text is measured with the bundled fonts.
    pub fn frame(&mut self, scene: &Scene, viewport: UiRect, input: UiInput) -> Option<UiFrame> {
        self.frame_in(&standalone_ui_context(), scene, viewport, input)
    }

    /// Lays out the scene's HUD, measuring text with `ui`.
    fn frame_in(
        &mut self,
        ui: &UiContext,
        scene: &Scene,
        viewport: UiRect,
        input: UiInput,
    ) -> Option<UiFrame> {
        let mut has_hud = false;
        let build = |ui: &UiContext| {
            let root = scene.build_hud(ui, viewport);
            has_hud = root.is_some();
            root.unwrap_or_else(container)
        };
        let frame = self
            .host
            .build_frame(ui, viewport, input, &self.theme, build);
        // Everything may have left the tree, such as a dialog that was all there was.
        (has_hud || !frame.paint_commands.is_empty()).then_some(frame)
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
        self.cursor = None;
        let viewport = UiRect::from_min_size(
            UiPoint::new(rect.min.x, rect.min.y),
            UiSize::new(rect.width(), rect.height()),
        );
        let ui = ui_context_with_fonts(painter.ctx(), FontSet::Project);
        let Some(frame) = self.frame_in(&ui, scene, viewport, input) else {
            return HudEvents::default();
        };
        self.cursor = frame.cursor;
        let registries = scene.registries();
        let render_context = registries.render_context();
        if !self.textures.has_backend() && !render_context.is_headless() {
            self.textures
                .set_backend(Box::new(RendererTextures(render_context.renderer())));
        }
        let assets = registries.assets();
        self.textures.begin_frame(assets);
        self.host.paint(painter, rect, &frame, |key| {
            self.textures.image(assets, render_context.device(), key)
        });
        frame.hud_events()
    }

    /// Whether the last [`SceneHud::paint`] left out images that were still
    /// loading.
    pub fn images_loading(&self) -> bool {
        self.host.images_loading()
    }

    /// The cursor the last [`SceneHud::paint`] asks for. The host shows it with
    /// [`UiHost::show_cursor`] while the pointer is the game view's.
    pub fn cursor(&self) -> Option<UiCursor> {
        self.cursor
    }

    /// The HUD's pointer input in `ctx`'s current pass: the latest pointer
    /// position, whether the primary button is down or ended a double-click,
    /// whether the secondary button is down, and the wheel's movement.
    pub fn pointer_input(ctx: &egui::Context) -> UiInput {
        UiHost::pointer_input(ctx)
    }

    /// The HUD's input in `ctx`'s current pass: [`Self::pointer_input`] and
    /// the pass's key presses, typed text and copy, cut, select-all,
    /// undo and redo shortcuts. A host gets both through
    /// [`InputState::hud_input`](crate::input::InputState::hud_input), which adds
    /// the gamepad and what the game asked of keyboard focus.
    pub fn input(ctx: &egui::Context) -> UiInput {
        UiHost::input(ctx)
    }
}

#[cfg(test)]
mod tests;
