mod kill_feed;
mod menu;
mod minimap;
mod paint;
mod scoreboard;

pub use menu::{menu_buttons, MenuAction, MenuButton, MenuScreen};

use crate::combat::{same_side, ComponentCombatStats};
use crate::game_state::ComponentGameState;
use crate::health::ComponentHealth;
use crate::player_volumes;
use crate::tank::ComponentTankController;
use calyx_engine::audio::Volumes;
use calyx_engine::component::{
    component, ComponentDepthOfField, ComponentEventContext, ComponentHud, ComponentID,
    ComponentLocalPostProcessVolume, ComponentOutline, ComponentReadContext, ComponentUpdate,
    HookTarget, LocalVolumeShape,
};
use calyx_engine::input::Input;
use calyx_engine::math::Transform;
use calyx_engine::profile_scope;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, GameObjectRef, Scene};
use calyx_engine::ui::{
    custom_paint, stack, Element, PaintCommand, PointerEvents, UiColor, UiContext, UiLength, UiRect,
};
use menu::VolumeSlider;
use nalgebra_glm::{vec2, vec4, Mat4, Vec3};
use paint::{Painter, BLACK, CYAN, LIGHT, MUTED, RED};
use std::path::Path;

/// Concept-driven presentation over real scene combat state. In play the HUD
/// captures no input and the scoreboard follows the existing held action;
/// outside play it shows the Game State's screens (`menu`), whose buttons
/// take clicks.
#[component(uuid = "b7f3a8d2-5c41-4e8b-9a6f-0d2e7c1b4f93", hooks(Update, Hud))]
#[derive(Clone)]
#[reflect_attr(name = "Tank HUD")]
#[serde(default)]
pub struct ComponentTankHud {
    pub screen_margin: f32,
    /// Standalone scenes count down this duration; zero selects elapsed time.
    /// A scene's Match Rules or Game State component supplies the
    /// authoritative clock instead.
    pub timer_duration: f32,
    pub low_damage_ratio: f32,
    pub high_damage_ratio: f32,
    #[serde(skip)]
    #[reflect_skip]
    pub scoreboard_open: bool,
    #[serde(skip)]
    #[reflect_skip]
    elapsed: f32,
    #[serde(skip)]
    #[reflect_skip]
    scoreboard_page: usize,
    #[serde(skip)]
    #[reflect_skip]
    scoreboard_blur: GameObjectRef,
    #[serde(skip)]
    #[reflect_skip]
    map_boundary: std::sync::Arc<std::sync::Mutex<minimap::BoundaryCache>>,
    /// What fog of war hid from this HUD's player.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) fog: crate::vision::FogState,
    /// The side's sight as the renderer's fog of war shows it, eased from
    /// one update to the next.
    #[serde(skip)]
    #[reflect_skip]
    fog_sight: crate::vision::sight::FogSight,
    /// The arena and tanks read at the last update, shared by everything
    /// that asks what this HUD's player's side sees until the next.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) vision_frame: Option<crate::vision::VisionFrame>,
    /// The volumes the menu's sliders show, or `None` until the first update
    /// loads the player's.
    #[serde(skip)]
    #[reflect_skip]
    volumes: Option<Volumes>,
}

impl Default for ComponentTankHud {
    fn default() -> Self {
        Self {
            screen_margin: 34.0,
            timer_duration: 300.0,
            low_damage_ratio: 0.15,
            high_damage_ratio: 0.5,
            scoreboard_open: false,
            elapsed: 0.0,
            scoreboard_page: 0,
            scoreboard_blur: Default::default(),
            map_boundary: Default::default(),
            fog: Default::default(),
            fog_sight: Default::default(),
            vision_frame: None,
            volumes: None,
        }
    }
}

impl ComponentTankHud {
    /// Loads the player's volumes from `file` in the first update, which
    /// leaves the project's when there are none, and saves the ones a slider
    /// of the menu `moved`.
    fn update_volumes(
        &mut self,
        volumes: &mut Volumes,
        moved: impl Fn(&str) -> Option<f32>,
        file: Option<&Path>,
    ) {
        if self.volumes.is_none() {
            if let Some(saved) = file.and_then(player_volumes::load) {
                *volumes = saved;
            }
        }
        let before = *volumes;
        for slider in VolumeSlider::ALL {
            if let Some(percent) = moved(slider.element_id()) {
                *slider.volume(volumes) = percent / 100.0;
            }
        }
        if let Some(file) = file.filter(|_| *volumes != before) {
            player_volumes::save(file, *volumes);
        }
        self.volumes = Some(*volumes);
    }

    fn advance(&mut self, dt: f32) {
        if dt.is_finite() {
            self.elapsed += dt.max(0.0);
        }
    }

    fn time(&self, scene: &Scene) -> f32 {
        if let Some(rules) = crate::match_rules::match_rules(scene) {
            return rules
                .time_remaining()
                .unwrap_or_else(|| rules.elapsed().floor());
        }
        scene
            .objects_with::<ComponentGameState>()
            .find_map(|object| {
                scene.read_component::<ComponentGameState, _, _>(object, |state| {
                    if state.match_duration > 0.0 {
                        state.match_time_remaining.max(0.0)
                    } else {
                        state.phase_elapsed.max(0.0).floor()
                    }
                })
            })
            .unwrap_or_else(|| {
                if self.timer_duration > 0.0 {
                    (self.timer_duration - self.elapsed).max(0.0)
                } else {
                    self.elapsed.floor()
                }
            })
    }
}

impl ComponentUpdate for ComponentTankHud {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext { scene, .. }: ComponentEventContext,
        resources: &mut Resources,
        input: &Input,
    ) {
        let screen = MenuScreen::in_scene(scene);
        update_menu(scene, resources, input, screen);
        let _ = this.write(scene, |hud| {
            hud.update_volumes(
                &mut resources.audio.volumes,
                |slider| input.hud_slider(slider),
                player_volumes::volumes_file().as_deref(),
            );
        });
        // The final scoreboard stays up once the match is over; the menu and
        // the lobby have none.
        let open = match screen {
            Some(MenuScreen::MainMenu | MenuScreen::Lobby) => false,
            Some(MenuScreen::GameOver) => true,
            None => input.action("scoreboard").pressed() || crate::match_rules::match_over(scene),
        };
        let dt = resources.time.delta_time();
        let pages = scoreboard::Scoreboard::in_scene(scene, this.game_object()).page_count();
        let _ = this.write(scene, |hud| {
            if !open {
                hud.scoreboard_page = 0;
            } else if input.scroll_delta().y < 0.0 {
                hud.scoreboard_page = hud.scoreboard_page.saturating_add(1);
            } else if input.scroll_delta().y > 0.0 {
                hud.scoreboard_page = hud.scoreboard_page.saturating_sub(1);
            }
            hud.scoreboard_page = hud.scoreboard_page.min(pages - 1);
            hud.scoreboard_open = open;
            hud.advance(dt);
        });
        let previous = this
            .read(scene, |hud| hud.scoreboard_blur)
            .unwrap_or_default();
        // Every screen over the arena blurs it.
        let blur = update_scoreboard_blur(
            scene,
            this.game_object(),
            open || screen.is_some(),
            previous,
        );
        let _ = this.write(scene, |hud| hud.scoreboard_blur = blur);
        // Read the arena once this frame; fog, the HUD and every fog refresh
        // until the next update share it.
        let frame = {
            profile_scope!("Read arena");
            crate::vision::VisionFrame::read(scene)
        };
        let vision = frame.vision(scene, this.game_object());
        if let Some(mut fog) = this.write(scene, |hud| std::mem::take(&mut hud.fog)) {
            fog.advance(dt);
            crate::vision::apply_fog_seen(scene, this.game_object(), &mut fog, &vision);
            let _ = this.write(scene, |hud| hud.fog = fog);
        }
        if let Some(sight) = this.write(scene, |hud| {
            hud.fog_sight.update(&vision, dt);
            hud.vision_frame = Some(frame);
            hud.fog_sight.sight().clone()
        }) {
            crate::vision::sight::show_sight(scene, &sight);
        }
    }
}

/// Acts on the menu button the HUD reported clicked, or on Enter for the
/// screen's main choice. A click completes on the release, which keeps it
/// from also firing the tank's gun once the match starts.
fn update_menu(
    scene: &mut Scene,
    resources: &mut Resources,
    input: &Input,
    screen: Option<MenuScreen>,
) {
    let Some(screen) = screen else {
        return;
    };
    let chosen = if input.action("menu_confirm").just_pressed() {
        Some(screen.primary())
    } else {
        MenuAction::ALL
            .into_iter()
            .find(|action| input.hud_clicked(action.element_id()))
    };
    if let Some(action) = chosen {
        choose(scene, resources, action);
    }
}

/// Does what a menu button does: asks the scene's Game State to move on, or
/// the host to leave play once the click has been heard.
pub fn choose(scene: &mut Scene, resources: &mut Resources, action: MenuAction) {
    log::info!("Menu choice: {action:?}");
    let click = crate::match_sounds::click(scene, resources);
    if action == MenuAction::Quit {
        crate::match_sounds::quit_after(scene, resources, click);
        return;
    }
    let Some(state) = scene.objects_with::<ComponentGameState>().next() else {
        return;
    };
    let _ = scene.write_component::<ComponentGameState, _>(state, |state| match action {
        MenuAction::Play => state.enter_lobby_requested = true,
        MenuAction::Ready => {
            // Bots are always ready, so the local player readying starts the
            // match.
            state.players_ready = true;
            state.start_match_requested = true;
        }
        MenuAction::MainMenu => state.return_to_menu_requested = true,
        MenuAction::Rematch => state.restart_match_requested = true,
        MenuAction::Quit => {}
    });
}

/// A transient local volume defocuses the backdrop and suppresses late ink;
/// removing it restores the scene's existing post-processing without editing assets.
fn update_scoreboard_blur(
    scene: &mut Scene,
    owner: GameObject,
    open: bool,
    previous: GameObjectRef,
) -> GameObjectRef {
    let camera_position = scene
        .main_camera()
        .map(|(camera, _)| scene.world_transform(camera).position);
    if !open || camera_position.is_none() {
        if let Some(object) = previous.game_object(scene) {
            scene.delete(object);
        }
        return Default::default();
    }
    let object = previous.game_object(scene).unwrap_or_else(|| {
        let object = scene.create(
            Some(ComponentID {
                name: "Scoreboard Backdrop".to_string(),
                ..Default::default()
            }),
            Some(owner),
        );
        scene.add_component(
            object,
            ComponentLocalPostProcessVolume {
                shape: LocalVolumeShape::Sphere { radius: 0.25 },
                blend_distance: 0.0,
                weight: 1.0,
                priority: i32::MAX,
                ..Default::default()
            },
        );
        // Ink is composited after DOF. Fade its styles out only in this local
        // overlay volume so sharp silhouettes cannot redraw over the blur.
        scene.add_component(object, ComponentOutline::default());
        scene.add_component(
            object,
            ComponentDepthOfField {
                focus_distance: 0.0,
                focus_range: 0.01,
                max_blur: 30.0,
            },
        );
        object
    });
    scene.set_world_transform(
        object,
        Transform::from_xyz(
            camera_position.unwrap().x,
            camera_position.unwrap().y,
            camera_position.unwrap().z,
        )
        .matrix(),
    );
    GameObjectRef::new(scene.uuid(object))
}

impl ComponentHud for ComponentTankHud {
    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        ui: &UiContext,
        viewport: UiRect,
    ) -> Option<Element> {
        this.read(ctx.scene, |hud| {
            Self::paint_hud(hud, ctx.scene, ctx.game_object, ui, viewport)
        })
        .flatten()
    }
}

impl ComponentTankHud {
    /// The HUD of `player`'s tank: the menus before a match, the in-match
    /// overlays and minimap, and the scoreboard.
    fn paint_hud(
        hud: &Self,
        scene: &Scene,
        player: GameObject,
        ui: &UiContext,
        viewport: UiRect,
    ) -> Option<Element> {
        if !scene.has::<ComponentTankController>(player) {
            return None;
        }
        let mut p = Painter::new(viewport);
        let width = viewport.width() / p.scale;
        let height = viewport.height() / p.scale;
        let margin = hud.screen_margin.max(12.0).min(width * 0.1);
        // The arena and tanks the last update read, shared with fog of war;
        // read now only before the first update.
        let read;
        let frame = match &hud.vision_frame {
            Some(frame) => frame,
            None => {
                read = crate::vision::VisionFrame::read(scene);
                &read
            }
        };
        let mut map = minimap::minimap_state_from(scene, player, frame);
        for blip in &mut map.blips {
            blip.presence = hud.fog.presence(blip.id);
        }
        if !hud.fog_sight.sight().viewers.is_empty() {
            // The map lights what the main view's fog shows, eased alike.
            map.sight.clone_from(hud.fog_sight.sight());
        }
        let screen = MenuScreen::in_scene(scene);
        match screen {
            Some(MenuScreen::MainMenu) => {
                let volumes = hud.volumes.unwrap_or_default();
                menu::paint_main_menu(&mut p, ui, scene, volumes, width, height);
                let buttons = menu_buttons(MenuScreen::MainMenu, width, height);
                let sliders = menu::volume_sliders(volumes, width, height);
                return Some(finish_hud(p, viewport, &buttons).children(sliders));
            }
            Some(MenuScreen::Lobby) => {
                menu::paint_lobby(&mut p, ui, scene, player, width, height);
                let buttons = menu_buttons(MenuScreen::Lobby, width, height);
                return Some(finish_hud(p, viewport, &buttons));
            }
            Some(MenuScreen::GameOver) | None => {}
        }
        let scoreboard_open = hud.scoreboard_open
            || crate::match_rules::match_over(scene)
            || screen == Some(MenuScreen::GameOver);
        if !scoreboard_open {
            paint_world(&mut p, scene, player, hud, &map, width, height);
            let feed_width = (width * 0.24).clamp(230.0, 390.0);
            let feed_height = (height * 0.043).clamp(28.0, 42.0);
            kill_feed::paint_feed(
                &mut p,
                scene,
                player,
                width - margin - feed_width,
                margin,
                feed_width,
                feed_height,
            );
            let radius = (width * 0.068).clamp(66.0, 128.0).min(height * 0.18);
            minimap::paint_map(
                &mut p,
                &map,
                &hud.map_boundary,
                margin + radius + 4.0,
                margin + radius + 14.0,
                radius,
            );
            let tw = (width * 0.16).clamp(160.0, 270.0) * 0.82;
            let th = (height * 0.09).clamp(60.0, 88.0) * 0.82;
            p.plate((width - tw) * 0.5, margin, tw, th);
            p.middle(
                width * 0.5,
                margin + th * 0.51,
                format_time(hud.time(scene)),
                th * 0.61,
                LIGHT,
                None,
            );
        }
        let mut buttons = Vec::new();
        if scoreboard_open {
            let end_screen = screen == Some(MenuScreen::GameOver);
            scoreboard::paint_scoreboard(
                &mut p,
                &scoreboard::Scoreboard::in_scene(scene, player),
                width,
                height,
                hud.scoreboard_page,
                if end_screen {
                    menu::game_over_reserve(height)
                } else {
                    0.0
                },
            );
            if end_screen {
                buttons = menu_buttons(MenuScreen::GameOver, width, height);
            }
        }
        Some(finish_hud(p, viewport, &buttons))
    }
}

/// The HUD's painted layer with `buttons` over it. Only the buttons take
/// pointer input.
fn finish_hud(mut p: Painter, viewport: UiRect, buttons: &[MenuButton]) -> Element {
    p.commands.push(PaintCommand::PopClip);
    // Painted for the whole view, which is the rectangle the element is given.
    let commands = p.commands;
    let painted = custom_paint(move |_| commands.clone())
        .id("sandbox-ui")
        .width(UiLength::Px(viewport.width()))
        .height(UiLength::Px(viewport.height()))
        .pointer_events(PointerEvents::None);
    if buttons.is_empty() {
        return painted;
    }
    stack()
        .width(UiLength::Px(viewport.width()))
        .height(UiLength::Px(viewport.height()))
        .pointer_events(PointerEvents::None)
        .child(painted)
        .children(menu::button_elements(buttons))
}

fn format_time(seconds: f32) -> String {
    let seconds = seconds.max(0.0).ceil() as u32;
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

fn health_ratio(health: f32, max: f32) -> f32 {
    if max > 0.0 {
        (health / max).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

struct Projection {
    matrix: Mat4,
    width: f32,
    height: f32,
}

impl Projection {
    fn scene(scene: &Scene, width: f32, height: f32) -> Option<Self> {
        let (object, camera) = scene.main_camera()?;
        Some(Self {
            matrix: camera.camera(width / height).projection
                * scene.world_transform(object).inverse_matrix(),
            width,
            height,
        })
    }

    fn point(&self, position: Vec3) -> Option<(f32, f32)> {
        let clip = self.matrix * vec4(position.x, position.y, position.z, 1.0);
        if clip.w <= 0.0 {
            return None;
        }
        let n = clip.xyz() / clip.w;
        if !n.iter().all(|v| v.is_finite()) || n.z < 0.0 || n.z > 1.0 {
            return None;
        }
        Some((
            (n.x + 1.0) * 0.5 * self.width,
            (1.0 - n.y) * 0.5 * self.height,
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum DamageTier {
    Low,
    Normal,
    High,
}

fn damage_tier(amount: f32, max: f32, low: f32, high: f32) -> DamageTier {
    let ratio = amount / max.max(f32::EPSILON);
    if ratio >= high.max(low).max(0.0) {
        DamageTier::High
    } else if ratio < low.max(0.0) {
        DamageTier::Low
    } else {
        DamageTier::Normal
    }
}

#[derive(Clone, Copy, Debug)]
struct ScreenBounds {
    left: f32,
    right: f32,
    top: f32,
}

impl Projection {
    fn visual_bounds(&self, scene: &Scene, object: GameObject) -> Option<ScreenBounds> {
        let mut points = scene
            .visual_bound_corners(object)
            .into_iter()
            .filter_map(|point| self.point(point));
        let (x, y) = points.next()?;
        let mut bounds = ScreenBounds {
            left: x,
            right: x,
            top: y,
        };
        for (x, y) in points {
            bounds.left = bounds.left.min(x);
            bounds.right = bounds.right.max(x);
            bounds.top = bounds.top.min(y);
        }
        Some(bounds)
    }
}

/// Fill width of every world health bar, in HUD units. Fixed so a bar never
/// grows or shrinks with the entity's size, heading or distance; it matches
/// the player tank's bar at spawn heading under the default chase camera.
const HP_BAR_WIDTH: f32 = 64.0;
/// Fill thickness of every world health bar, in HUD units.
const HP_BAR_THICKNESS: f32 = 7.0;

/// Centre and width of an entity's health bar. Only the position follows the
/// projected bounds: centred over them, just above their top edge.
fn hp_anchor(bounds: ScreenBounds) -> (f32, f32, f32) {
    (
        (bounds.left + bounds.right) * 0.5,
        bounds.top - 8.0,
        HP_BAR_WIDTH,
    )
}

/// Height of an ammo notch, in HUD units.
const NOTCH_HEIGHT: f32 = 5.0;
/// Share of the space from one ammo notch to the next that is gap, so more
/// rounds narrow the gaps and the row keeps its width.
const NOTCH_GAP: f32 = 0.25;
/// Thickness of the reload bar under the ammo notches, in HUD units.
const RELOAD_BAR_THICKNESS: f32 = 2.0;

/// Paints a cannon's ammo under a world bar with the centre and fill width
/// `bar`, as [`hp_anchor`] gives them: one notch per round of `max_ammo`,
/// lit while the round is loaded and dim once it is spent. `reload`, the
/// progress of a reload from 0 to 1, fills a thin bar under the notches.
fn paint_ammo(
    p: &mut Painter,
    bar: (f32, f32, f32),
    ammo: u32,
    max_ammo: u32,
    reload: Option<f32>,
) {
    if max_ammo == 0 {
        return;
    }
    let (x, y, w) = bar;
    // The row lines up with the bar's fill and shares its bottom outline.
    let left = x - w * 0.5 - 1.0;
    let width = w + 2.0;
    let frame_top = y + HP_BAR_THICKNESS * 0.5 + 1.0;
    let top = frame_top + 2.0;
    let reload_height = reload.map_or(0.0, |_| RELOAD_BAR_THICKNESS + 1.0);
    p.fill(
        left - 2.0,
        frame_top,
        width + 4.0,
        NOTCH_HEIGHT + reload_height + 4.0,
        BLACK,
        2.0,
    );
    let pitch = width / (max_ammo as f32 - NOTCH_GAP);
    for round in 0..max_ammo {
        p.fill(
            left + round as f32 * pitch,
            top,
            pitch * (1.0 - NOTCH_GAP),
            NOTCH_HEIGHT,
            if round < ammo { LIGHT } else { paint::SPENT },
            1.0,
        );
    }
    if let Some(progress) = reload {
        p.fill(
            left,
            top + NOTCH_HEIGHT + 1.0,
            width * progress,
            RELOAD_BAR_THICKNESS,
            LIGHT,
            0.0,
        );
    }
}

fn paint_world(
    p: &mut Painter,
    scene: &Scene,
    player: GameObject,
    hud: &ComponentTankHud,
    map: &minimap::MinimapState,
    width: f32,
    height: f32,
) {
    let Some(projection) = Projection::scene(scene, width, height) else {
        return;
    };
    for object in scene.objects_with::<ComponentHealth>() {
        let Some(health) = scene
            .read_component::<ComponentHealth, _, _>(object, |h| *h)
            .filter(|h| !h.dead && h.max_health > 0.0)
        else {
            continue;
        };
        if !scene.is_visible_in_hierarchy(object) {
            continue;
        }
        let position = scene.world_transform(object).position;
        let friendly = object == player || same_side(scene, player, object);
        // An enemy's bar fades with it as fog closes over or clears from it.
        let opacity = if friendly {
            1.0
        } else {
            let visible = map
                .vision
                .sees_unit(scene.uuid(object), vec2(position.x, position.z));
            hud.fog
                .presence(scene.uuid(object))
                .unwrap_or(if visible { 1.0 } else { 0.0 })
        };
        if opacity <= 0.0 {
            continue;
        }
        let faded = |color: UiColor| {
            if opacity >= 1.0 {
                color
            } else {
                color.with_alpha(color.a as f32 / 255.0 * opacity)
            }
        };
        let Some(bounds) = projection.visual_bounds(scene, object) else {
            continue;
        };
        let (x, y, w) = hp_anchor(bounds);
        let h = HP_BAR_THICKNESS;
        let outer_radius = (h * 0.5 + 3.0) * 0.78;
        p.fill(
            x - w * 0.5 - 3.0,
            y - h * 0.5 - 3.0,
            w + 6.0,
            h + 6.0,
            faded(BLACK),
            outer_radius,
        );
        let left = x - w * 0.5 - 1.0;
        let top = y - h * 0.5 - 1.0;
        let inner_w = w + 2.0;
        let inner_h = h + 2.0;
        p.fill(
            left,
            top,
            inner_w,
            inner_h,
            faded(paint::PANEL),
            outer_radius - 2.0,
        );
        let trail = health
            .damage_trail
            .edge(health.current_health, health.max_health, health.dead);
        let trailing_width = inner_w * health_ratio(trail, health.max_health);
        let fill = inner_w * health_ratio(health.current_health, health.max_health);
        if trailing_width > fill {
            p.fill(
                left,
                top,
                trailing_width,
                inner_h,
                faded(LIGHT),
                outer_radius - 2.0,
            );
        }
        if fill > 0.0 {
            p.fill(
                left,
                top,
                fill,
                inner_h,
                faded(if friendly { CYAN } else { RED }),
                outer_radius - 2.0,
            );
        }
        if object == player {
            let _ = scene.read_component::<ComponentTankController, _, _>(player, |tank| {
                paint_ammo(
                    p,
                    (x, y, w),
                    tank.ammo,
                    tank.max_ammo,
                    tank.reload_progress(),
                );
            });
        }
        if !friendly {
            p.polygon(
                &[
                    (x - 8.0, y + h * 0.5 + 7.0),
                    (x + 8.0, y + h * 0.5 + 7.0),
                    (x, y + h * 0.5 + 19.0),
                ],
                faded(BLACK),
            );
            p.polygon(
                &[
                    (x - 5.5, y + h * 0.5 + 8.5),
                    (x + 5.5, y + h * 0.5 + 8.5),
                    (x, y + h * 0.5 + 16.0),
                ],
                faded(RED),
            );
        }
    }
    let aim = scene
        .read_component::<ComponentTankController, _, _>(player, |c| c.crosshair)
        .and_then(|r| r.game_object(scene))
        .and_then(|o| projection.point(scene.world_transform(o).position));
    let _ = scene.read_component::<ComponentCombatStats, _, _>(player, |stats| {
        for (index, hit) in stats.feedback.iter().enumerate() {
            if hit.age >= crate::combat::DAMAGE_FEEDBACK_LIFETIME {
                continue;
            }
            let target = GameObjectRef::new(hit.target).game_object(scene);
            let at = target.map_or(hit.position, |target| {
                scene.world_transform(target).position
            });
            // Brush hides the numbers of a tank it hides.
            if !target.is_some_and(|target| crate::vision::is_friendly(scene, player, target))
                && !map.vision.sees_unit(hit.target, vec2(at.x, at.z))
            {
                continue;
            }
            let bounds = target.and_then(|target| projection.visual_bounds(scene, target));
            let anchor = bounds
                .map(hp_anchor)
                .map(|(x, y, w)| (x - w * 0.4, y - 25.0))
                .or_else(|| projection.point(hit.position).map(|(x, y)| (x, y - 70.0)));
            let Some((x, base_y)) = anchor else {
                continue;
            };
            // New hits are appended; each newer hit sits above the surviving older hits.
            let stack = stats.feedback[..index]
                .iter()
                .filter(|older| {
                    older.target == hit.target
                        && older.age < crate::combat::DAMAGE_FEEDBACK_LIFETIME
                })
                .count();
            let tier = damage_tier(
                hit.amount,
                hit.max_health,
                hud.low_damage_ratio,
                hud.high_damage_ratio,
            );
            let (size, color) = match tier {
                DamageTier::High => (35.0, RED),
                DamageTier::Normal => (28.0, LIGHT),
                DamageTier::Low => (23.0, MUTED),
            };
            let pop = 1.0 + 0.22 * (1.0 - hit.age / 0.14).clamp(0.0, 1.0);
            let opacity =
                ((crate::combat::DAMAGE_FEEDBACK_LIFETIME - hit.age) / 0.35).clamp(0.0, 1.0);
            let number = if hit.amount < 1.0 {
                format!("-{:.1}", hit.amount)
            } else {
                format!("-{:.0}", hit.amount)
            };
            let number = if tier == DamageTier::High {
                format!("{number}!")
            } else {
                number
            };
            p.label(
                x,
                base_y - stack as f32 * 35.0 - hit.age * 10.0,
                number,
                size,
                color.with_alpha(opacity),
                calyx_engine::ui::Anchor::CenterRight,
                None,
                true,
                Some(3.0),
            );
            if let Some(PaintCommand::Text(label)) = p.commands.last_mut() {
                label.scale = pop;
            }
        }
        if let Some(hit) = stats
            .feedback
            .iter()
            .filter(|h| h.age < 0.25)
            .min_by(|a, b| a.age.total_cmp(&b.age))
        {
            if let Some((x, y)) = aim {
                let scale = 1.0 + 0.25 * (1.0 - hit.age / 0.1).clamp(0.0, 1.0);
                let opacity = ((0.25 - hit.age) / 0.1).clamp(0.0, 1.0);
                for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    let points = |outer: f32, inner: f32, thick: f32| {
                        [
                            (x + dx * inner * scale, y + dy * inner * scale),
                            (x + dx * outer * scale, y + dy * (outer - thick) * scale),
                            (
                                x + dx * (outer + 2.0) * scale,
                                y + dy * (outer + 2.0) * scale,
                            ),
                            (x + dx * (outer - thick) * scale, y + dy * outer * scale),
                        ]
                    };
                    p.polygon(&points(32.0, 8.0, 10.0), BLACK.with_alpha(opacity));
                    p.polygon(&points(29.0, 11.0, 6.0), LIGHT.with_alpha(opacity));
                }
            }
        }
    });
}

#[cfg(test)]
mod tests;
