mod kill_feed;
mod menu;
pub(crate) mod minimap;
pub(crate) mod paint;
pub(crate) mod pieces;
mod scoreboard;

pub use menu::{MenuAction, MenuScreen};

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
    column, custom_paint, stack, Anchor, Element, PaintCommand, PointerEvents, UiColor, UiContext,
    UiLength, UiRect,
};
use menu::VolumeSlider;
use nalgebra_glm::{vec2, vec4, Mat4, Vec3};
use paint::{Painter, AMBER, BLUE, GREY, INK, PAPER, RED};
use pieces::{ammo, marker, number, pinned, unit, HitLook, MARGIN};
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
        _ui: &UiContext,
        viewport: UiRect,
    ) -> Option<Element> {
        this.read(ctx.scene, |hud| {
            Self::hud(hud, ctx.scene, ctx.game_object, viewport)
        })
        .flatten()
    }
}

impl ComponentTankHud {
    /// The HUD of `player`'s tank: the menus before a match, the in-match
    /// overlays and minimap, and the scoreboard.
    fn hud(hud: &Self, scene: &Scene, player: GameObject, viewport: UiRect) -> Option<Element> {
        if !scene.has::<ComponentTankController>(player) {
            return None;
        }
        let (width, height) = (viewport.width(), viewport.height());
        let u = unit(width, height);
        let p = Painter::new(viewport);
        let screen = MenuScreen::in_scene(scene);
        match screen {
            Some(MenuScreen::MainMenu) => {
                let volumes = hud.volumes.unwrap_or_default();
                let menu = menu::main_menu(scene, volumes, u);
                return Some(finish_hud(p, viewport, vec![menu]));
            }
            Some(MenuScreen::Lobby) => {
                let lobby = menu::lobby(scene, player, u);
                return Some(finish_hud(p, viewport, vec![lobby]));
            }
            Some(MenuScreen::GameOver) | None => {}
        }
        let board = scoreboard::Scoreboard::in_scene(scene, player);
        let over = screen == Some(MenuScreen::GameOver);
        if over || hud.scoreboard_open || crate::match_rules::match_over(scene) {
            let card = board.element(hud.scoreboard_page, over, u);
            return Some(finish_hud(p, viewport, vec![card]));
        }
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
        let mut p = p;
        paint_world(&mut p, scene, player, hud, &map, width, height, u);
        let [own, other] = board.scores().map(|score| score.to_string());
        let score = pieces::score_bar(own, pieces::clock(hud.time(scene)), other, u);
        let feed = pieces::feed(kill_feed::lines(scene, player), u);
        let map = minimap::map_element(map, Vec::new(), hud.map_boundary.clone(), 236.0 * u, u);
        Some(finish_hud(
            p,
            viewport,
            match_layout(map, column().child(score), feed, None, u),
        ))
    }
}

/// Where the parts of the HUD go during a match: the map, the scores with
/// what belongs under them, the kill feed and the controls.
pub(crate) fn match_layout(
    map: Element,
    scores: Element,
    feed: Element,
    controls: Option<Element>,
    u: f32,
) -> Vec<Element> {
    let (x, y) = (MARGIN * u, 22.0 * u);
    let mut parts = vec![
        pinned(map, Anchor::TopLeft, x, y),
        pinned(scores, Anchor::TopCenter, 0.0, y),
        pinned(feed, Anchor::TopRight, -x, y),
    ];
    parts.extend(controls.map(|controls| pinned(controls, Anchor::BottomCenter, 0.0, -x)));
    parts
}

/// What is painted over the world with the `parts` of the HUD over it. Only
/// buttons and sliders in them take pointer input.
pub(crate) fn finish_hud(mut p: Painter, viewport: UiRect, parts: Vec<Element>) -> Element {
    p.commands.push(PaintCommand::PopClip);
    // Painted for the whole view, which is the rectangle the element is given.
    let commands = p.commands;
    let world = custom_paint(move |_| commands.clone())
        .id("sandbox-ui")
        .width(UiLength::Px(viewport.width()))
        .height(UiLength::Px(viewport.height()))
        .pointer_events(PointerEvents::None);
    stack()
        .width(UiLength::Px(viewport.width()))
        .height(UiLength::Px(viewport.height()))
        .pointer_events(PointerEvents::None)
        .child(world)
        .children(parts)
        .child(pieces::fps_counter(unit(
            viewport.width(),
            viewport.height(),
        )))
}

fn health_ratio(health: f32, max: f32) -> f32 {
    if max > 0.0 {
        (health / max).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

pub(crate) struct Projection {
    matrix: Mat4,
    /// Which way in the world is up on the screen.
    up: Vec3,
    width: f32,
    height: f32,
}

impl Projection {
    pub(crate) fn scene(scene: &Scene, width: f32, height: f32) -> Option<Self> {
        let (object, camera) = scene.main_camera()?;
        let pose = scene.world_transform(object);
        Some(Self {
            matrix: camera.camera(width / height).projection * pose.inverse_matrix(),
            up: pose.rotation * Vec3::y(),
            width,
            height,
        })
    }

    pub(crate) fn point(&self, position: Vec3) -> Option<(f32, f32)> {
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
pub(crate) struct ScreenBounds {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

impl Projection {
    pub(crate) fn visual_bounds(&self, scene: &Scene, object: GameObject) -> Option<ScreenBounds> {
        let mut points = scene
            .visual_bound_corners(object)
            .into_iter()
            .filter_map(|point| self.point(point));
        let (x, y) = points.next()?;
        let mut bounds = ScreenBounds {
            left: x,
            right: x,
            top: y,
            bottom: y,
        };
        for (x, y) in points {
            bounds.left = bounds.left.min(x);
            bounds.right = bounds.right.max(x);
            bounds.top = bounds.top.min(y);
            bounds.bottom = bounds.bottom.max(y);
        }
        Some(bounds)
    }
}

/// Width and height of the card with a tank's health over it, in design
/// points. Fixed, so it never grows or shrinks with the tank's size, heading
/// or distance.
const HEALTH_CARD: (f32, f32) = (76.0, 14.0);

/// How far up the screen from a tank's middle its card clears the hull at
/// every heading, in metres.
const CARD_REACH: f32 = 1.6;

impl Projection {
    /// The middle of the bottom of the card over a tank with its middle at
    /// `center`. Only the tank's position moves it, never its heading.
    pub(crate) fn over(&self, center: Vec3, u: f32) -> Option<(f32, f32)> {
        let (x, _) = self.point(center)?;
        let (_, y) = self.point(center + self.up * CARD_REACH)?;
        // Room for the ammo strip under the card.
        Some((x, y - (8.0 + 18.0) * u))
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_world(
    p: &mut Painter,
    scene: &Scene,
    player: GameObject,
    hud: &ComponentTankHud,
    map: &minimap::MinimapState,
    width: f32,
    height: f32,
    u: f32,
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
        let Some((x, y)) = projection.over(position, u) else {
            continue;
        };
        paint_health(
            p,
            x,
            y,
            &health,
            if friendly { BLUE } else { RED },
            opacity,
            u,
        );
        if object == player {
            let _ = scene.read_component::<ComponentTankController, _, _>(player, |tank| {
                let reload = tank.reload_progress();
                ammo(p, x, y + 4.0 * u, tank.ammo, tank.max_ammo, reload, u);
            });
        }
    }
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
            let Some((x, y)) = hit_point(bounds, projection.point(hit.position)) else {
                continue;
            };
            // Each newer hit sits above the older ones still showing.
            let below = stats.feedback[..index]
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
            let look = match tier {
                DamageTier::High => HitLook::Heavy,
                DamageTier::Normal => HitLook::Hit,
                DamageTier::Low => HitLook::Small,
            };
            // Only the newest hit on a target has a marker.
            let newest = !stats.feedback[index + 1..]
                .iter()
                .any(|newer| newer.target == hit.target);
            if newest {
                let look = if target.is_none() {
                    HitLook::Knockout
                } else {
                    look
                };
                marker(p, x, y, look, hit.age, u);
            }
            let y = y - (56.0 + 48.0 * below as f32) * u;
            number(p, x + 52.0 * u, y, look, hit.amount, hit.age, u);
        }
    });
}

/// The middle of something hit: that of its bounds while it is there.
pub(crate) fn hit_point(
    bounds: Option<ScreenBounds>,
    position: Option<(f32, f32)>,
) -> Option<(f32, f32)> {
    bounds
        .map(|b| ((b.left + b.right) * 0.5, (b.top + b.bottom) * 0.5))
        .or(position)
}

/// A tank's health over it, its card's bottom at `y`. What it just lost
/// stays amber for a moment.
fn paint_health(
    p: &mut Painter,
    x: f32,
    y: f32,
    health: &ComponentHealth,
    side: UiColor,
    opacity: f32,
    u: f32,
) {
    let faded = |color: UiColor| color.with_alpha(opacity);
    let (w, h, edge) = (HEALTH_CARD.0 * u, HEALTH_CARD.1 * u, 3.0 * u);
    let (left, top) = (x - w * 0.5, y - h);
    p.fill(
        left - u,
        top - u,
        w + 2.0 * u,
        h + 2.0 * u,
        faded(INK),
        5.0 * u,
    );
    p.fill(left, top, w, h, faded(PAPER), 4.0 * u);
    let inner = w - 2.0 * edge;
    let mut bar = |share: f32, color: UiColor| {
        if share > 0.0 {
            p.fill(
                left + edge,
                top + edge,
                inner * share,
                h - 2.0 * edge,
                faded(color),
                2.0 * u,
            );
        }
    };
    bar(1.0, GREY);
    let trail = health
        .damage_trail
        .edge(health.current_health, health.max_health, health.dead);
    let current = health_ratio(health.current_health, health.max_health);
    let trail = health_ratio(trail, health.max_health);
    if trail > current {
        bar(trail, AMBER);
    }
    bar(current, side);
}

#[cfg(test)]
mod tests;
