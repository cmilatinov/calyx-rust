//! PROTOTYPE (#610): the prototype's HUD. The match's score, time and zones,
//! the map, the knockouts, each tank's knockout meter over it with what acts
//! on it, the player's guns and abilities, and the tells in the world:
//! capture rings, rail shots, blasts, the hook line, the boot and shields.

use super::abilities::{ComponentTankAbilities, Hook};
use super::domination::{zones, ComponentCaptureZone, ComponentDomination, TEAMS};
use super::drive;
use super::gadgets::{
    ComponentBouncePad, ComponentStickyBomb, ComponentTankGadgets, ComponentTether, SwapAim,
};
use super::guns::{muzzle, ComponentTankGuns, Gun};
use super::loadout::Ability;
use super::logic::Stance;
use super::pickups::{ComponentPickup, Gives};
use super::powerups::{self, ComponentTankPowerups, Powerup};
use super::tally::{self, Cause, Mark, MarkKind};
use super::well::ComponentGravityWell;
use super::{hull_center, team_of, wall_distance, ComponentFlash, ComponentKnockout, FlashKind};
use crate::hud::minimap::{
    map_element, minimap_state_from, BlipKind, BoundaryCache, MapRing, MinimapBlip, MinimapState,
};
use crate::hud::paint::{Painter, AMBER, BLUE, GREY, INK, PAPER, RED, SKY, WHITE};
use crate::hud::pieces::{
    self, ammo, clock, feed, heading, marker, menu_button, meter, number, popped, row_of, screen,
    table, unit, FeedLine, HitLook, Status, TableRow, Tile, ZoneLook,
};
use crate::hud::{finish_hud, hit_point, match_layout, Projection};
use crate::tank::ComponentTankController;
use crate::vision::{self, ground, PlayerFog, TankVision, VisionFrame};
use calyx_engine::component::{
    component, ComponentEventContext, ComponentHud, ComponentReadContext, ComponentUpdate,
    HookTarget,
};
use calyx_engine::input::Input;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, GameObjectRef, Scene};
use calyx_engine::ui::{column, row, AlignItems, Anchor, Element, UiColor, UiContext, UiRect};
use nalgebra_glm::{vec3, Vec3};
use std::sync::{Arc, Mutex};

/// The buttons under a finished match.
pub(crate) const AGAIN_BUTTON: &str = "poise-again";
pub(crate) const LEAVE_BUTTON: &str = "poise-leave";
/// The hook line's rope.
const ROPE: UiColor = UiColor::rgba(222, 196, 150, 255);
/// The spring boot's leather and its sole.
const LEATHER: UiColor = UiColor::rgba(150, 86, 42, 255);
const SOLE: UiColor = UiColor::rgba(52, 38, 30, 255);
/// The spring's steel.
const SPRING: UiColor = UiColor::rgba(205, 214, 222, 255);
/// The gravity well's tell.
const WELL: UiColor = UiColor::rgba(178, 108, 255, 255);
/// Coils of the boot's spring per metre it is stretched.
const COILS_PER_METRE: f32 = 2.2;
/// How many times its metre-and-a-half outline the boot is drawn.
const BOOT_SCALE: f32 = 1.6;
/// Half the width of the spring's coils, in metres.
const COIL_RADIUS: f32 = 0.28;
/// The radius of a full block shield, in metres.
const SHIELD_RADIUS: f32 = 2.4;
/// The colours of what acts on a tank: what holds it, what ties it.
const HELD: UiColor = UiColor::rgba(138, 82, 0, 255);
const TIED: UiColor = UiColor::rgba(106, 63, 181, 255);
/// The powerups' colours.
const TURBO: UiColor = UiColor::rgba(24, 122, 72, 255);
const HEAVY_HITS: UiColor = UiColor::rgba(170, 28, 120, 255);
const RAPID_FIRE: UiColor = UiColor::rgba(150, 98, 0, 255);
const REPAIR: UiColor = UiColor::rgba(0, 112, 124, 255);
/// The meter's colours, from calm to danger, and the percent each starts at.
const METER_COLORS: [(f32, UiColor); 4] = [
    (0.0, INK),
    (50.0, UiColor::rgba(122, 90, 0, 255)),
    (100.0, UiColor::rgba(160, 67, 0, 255)),
    (150.0, RED),
];

/// PROTOTYPE (#610). Draws the knockout meters, the knockouts, the
/// abilities and their tells for the player's tank. A tank driven by a dummy
/// draws nothing.
#[component(uuid = "01421efa-8077-4d4a-b80e-6d5942597cd4", hooks(Update, Hud))]
#[derive(Clone, Default)]
#[reflect_attr(name = "Knockout HUD (prototype)")]
#[serde(default)]
pub struct ComponentPoiseHud {
    #[serde(skip)]
    #[reflect_skip]
    map: Arc<Mutex<BoundaryCache>>,
    /// The player's fog of war. A tank the player does not drive has none.
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) fog: PlayerFog,
}

impl ComponentUpdate for ComponentPoiseHud {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext {
            scene, game_object, ..
        }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        if vision::local_player(scene) == Some(game_object) {
            vision::update_fog(scene, this.game_object(), resources.time.delta_time());
        }
    }
}

impl ComponentHud for ComponentPoiseHud {
    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        _ui: &UiContext,
        viewport: UiRect,
    ) -> Option<Element> {
        this.read(ctx.scene, |hud| {
            hud.build(ctx.scene, ctx.game_object, viewport)
        })
        .flatten()
    }
}

impl ComponentPoiseHud {
    fn build(&self, scene: &Scene, player: GameObject, viewport: UiRect) -> Option<Element> {
        scene.read_component::<ComponentTankController, _, _>(player, |_| ())?;
        if !super::is_player(scene, player) {
            return None;
        }
        let (width, height) = (viewport.width(), viewport.height());
        let u = unit(width, height);
        let mut p = Painter::new(viewport);
        let game = Game::of(scene);
        if let Some(winner) = game.winner {
            let card = end_screen(scene, player, winner, &game, u);
            return Some(finish_hud(p, viewport, vec![card]));
        }
        let map = self.map_state(scene, player);
        if let Some(projection) = Projection::scene(scene, width, height) {
            paint_world(&mut p, scene, &projection, player, &map.vision, u);
        }
        let [blue, red] = game.points.map(|points| format!("{:.0}", points.floor()));
        let zones = row()
            .gap(10.0 * u)
            .children(zone_looks(scene).into_iter().map(|zone| zone.element(u)));
        let scores = column()
            .gap(8.0 * u)
            .align_items(AlignItems::Center)
            .child(pieces::score_bar(blue, clock(game.time), red, u))
            .child(zones);
        let mut own = statuses(scene, player);
        own.extend(powerup_statuses(scene, player));
        let controls = column()
            .gap(10.0 * u)
            .align_items(AlignItems::Center)
            .child(
                row()
                    .gap(8.0 * u)
                    .children(own.into_iter().map(|status| status.element(44.0 * u))),
            )
            .child(controls(scene, player, u));
        let parts = match_layout(
            map_element(map, zone_rings(scene), self.map.clone(), 236.0 * u, u),
            scores,
            feed(feed_lines(scene, player), u),
            Some(controls),
            u,
        );
        Some(finish_hud(p, viewport, parts))
    }

    /// The map, with the tanks the player sees by their meters and their
    /// teams.
    fn map_state(&self, scene: &Scene, player: GameObject) -> MinimapState {
        // Read now only before the first update.
        let read;
        let frame = match &self.fog.frame {
            Some(frame) => frame,
            None => {
                read = VisionFrame::read(scene);
                &read
            }
        };
        let mut state = minimap_state_from(scene, player, frame);
        if !self.fog.sight.sight().viewers.is_empty() {
            // The map clears what the main view's fog shows, eased alike.
            state.sight.clone_from(self.fog.sight.sight());
        }
        state.blips = scene
            .objects_with::<ComponentKnockout>()
            .filter(|&tank| vision::is_live_tank(scene, tank))
            .map(|tank| {
                let pose = scene.world_transform(tank);
                let id = scene.uuid(tank);
                MinimapBlip {
                    kind: if tank == player {
                        BlipKind::Player
                    } else {
                        BlipKind::Tank
                    },
                    position: ground(pose.position),
                    heading: ground(pose.forward()).try_normalize(f32::EPSILON),
                    friendly: vision::is_friendly(scene, player, tank),
                    id,
                    presence: self.fog.state.presence(id),
                }
            })
            .collect();
        state
            .blips
            .sort_by_key(|blip| blip.kind == BlipKind::Player);
        state
    }
}

/// Everything over the world that the player sees, from the ground up.
/// Fog hides the objects the player does not see; `sight` says which places it
/// sees.
fn paint_world(
    p: &mut Painter,
    scene: &Scene,
    projection: &Projection,
    player: GameObject,
    sight: &TankVision,
    u: f32,
) {
    let tanks: Vec<_> = scene
        .objects_with::<ComponentKnockout>()
        .filter(|&tank| scene.is_visible(tank))
        .collect();
    paint_zones(p, scene, projection, u);
    paint_pickups(p, scene, projection, u);
    paint_wells(p, scene, projection);
    paint_gadgets(p, scene, projection, u);
    paint_swap(p, scene, projection, player, u);
    for &tank in &tanks {
        paint_auras(p, scene, projection, tank, u);
        paint_charge(p, scene, projection, tank);
        paint_shield(p, scene, projection, tank);
    }
    for &tank in &tanks {
        if let Some(abilities) = scene.read_component::<ComponentTankAbilities, _, _>(tank, |a| *a)
        {
            paint_swing(p, scene, projection, tank, &abilities);
            paint_hook_line(p, scene, projection, &abilities);
            paint_boot(p, projection, &abilities);
        }
    }
    paint_flashes(p, scene, projection, sight);
    for &tank in &tanks {
        paint_tank(p, scene, projection, player, tank, u);
    }
    paint_marks(p, scene, projection, player, u);
}

/// The scene's match, or without one nothing to win.
struct Game {
    points: [f32; 2],
    /// Seconds left.
    time: f32,
    winner: Option<u32>,
}

impl Game {
    fn of(scene: &Scene) -> Self {
        scene
            .objects_with::<ComponentDomination>()
            .find_map(|object| {
                scene.read_component::<ComponentDomination, _, _>(object, |game| Self {
                    points: game.score.points,
                    time: (game.time_limit - game.elapsed).max(0.0),
                    winner: game.score.winner,
                })
            })
            .unwrap_or_else(|| Self {
                // Knockouts count for the other side.
                points: [TEAMS[1], TEAMS[0]].map(|team| {
                    let fallen = scene
                        .objects_with::<ComponentKnockout>()
                        .filter_map(|tank| {
                            scene.read_component::<ComponentKnockout, _, _>(tank, |k| {
                                (k.team == team).then_some(k.state.knockouts)
                            })
                        });
                    fallen.flatten().sum::<u32>() as f32
                }),
                time: 0.0,
                winner: None,
            })
    }
}

fn zone_looks(scene: &Scene) -> Vec<ZoneLook> {
    zones(scene)
        .into_iter()
        .enumerate()
        .filter_map(|(i, (zone, _))| {
            let state = scene.read_component::<ComponentCaptureZone, _, _>(zone, |z| z.state)?;
            Some(ZoneLook {
                letter: ["A", "B", "C", "D", "E"].get(i).copied().unwrap_or("?"),
                owner: team_color(state.owner),
                taker: if state.contested {
                    AMBER
                } else {
                    bright(state.taker)
                },
                progress: if state.contested { 1.0 } else { state.progress },
            })
        })
        .collect()
}

/// The zones on the map, each in its owner's colour.
fn zone_rings(scene: &Scene) -> Vec<MapRing> {
    zones(scene)
        .into_iter()
        .filter_map(|(zone, center)| {
            scene.read_component::<ComponentCaptureZone, _, _>(zone, |zone| MapRing {
                center: ground(center),
                radius: zone.radius,
                color: zone
                    .state
                    .owner
                    .map_or(PAPER, |owner| team_color(Some(owner))),
            })
        })
        .collect()
}

/// "You" for the player, else the name of what the tank's prefab is under, such
/// as "Red 1": the tanks themselves are all named alike.
fn name_of(scene: &Scene, player: GameObject, tank: GameObject) -> String {
    if tank == player {
        "You".into()
    } else {
        scene.name(scene.parent(tank).unwrap_or(tank))
    }
}

fn feed_lines(scene: &Scene, player: GameObject) -> Vec<FeedLine> {
    let mut notes: Vec<_> = scene
        .objects_with::<ComponentKnockout>()
        .filter_map(|tank| Some((tank, tally::of(scene, tank).note?)))
        .collect();
    notes.sort_by(|a, b| a.1.age.total_cmp(&b.1.age));
    let who = |tank| {
        (
            name_of(scene, player, tank),
            team_color(team_of(scene, tank)),
        )
    };
    notes
        .into_iter()
        .take(4)
        .map(|(tank, note)| FeedLine {
            by: note.by.and_then(|(by, _)| by.game_object(scene)).map(who),
            icon: note.by.map_or("down", |(_, cause)| cause_icon(cause)),
            victim: who(tank),
            opacity: ((tally::NOTE_LIFETIME - note.age) / 0.5).clamp(0.0, 1.0),
        })
        .collect()
}

fn cause_icon(cause: Cause) -> &'static str {
    match cause {
        Cause::Gun(gun) => gun_icon(gun),
        Cause::Ability(ability) => ability_icon(ability),
    }
}

fn gun_icon(gun: Gun) -> &'static str {
    match gun {
        Gun::Rifle => "rifle",
        Gun::MachineGun => "mg",
        Gun::RailGun => "rail",
        Gun::RocketLauncher => "rocket",
    }
}

fn ability_icon(ability: Ability) -> &'static str {
    match ability {
        Ability::Hook => "hook",
        Ability::Boot => "boot",
        Ability::Block => "block",
        Ability::Mine => "mine",
        Ability::Well => "well",
        Ability::Swap => "swap",
        Ability::Pad => "pad",
        Ability::Slam => "slam",
        Ability::Wall => "wall",
        Ability::Tether => "tether",
        Ability::Sticky => "sticky",
    }
}

/// A powerup's icon and colour.
fn powerup_look(powerup: Powerup) -> (&'static str, UiColor) {
    match powerup {
        Powerup::Turbo => ("turbo", TURBO),
        Powerup::HeavyHits => ("heavy", HEAVY_HITS),
        Powerup::RapidFire => ("rapid", RAPID_FIRE),
        Powerup::Repair => ("repair", REPAIR),
    }
}

/// The powerups `tank` has now, each with how much of its time is left.
fn powerup_statuses(scene: &Scene, tank: GameObject) -> Vec<Status> {
    scene
        .read_component::<ComponentTankPowerups, _, _>(tank, |powerups| {
            powerups
                .active()
                .map(|(powerup, left)| {
                    let (icon, color) = powerup_look(powerup);
                    Status { icon, color, left }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What acts on `tank` now, each with how much of it is left.
fn statuses(scene: &Scene, tank: GameObject) -> Vec<Status> {
    let Some(knockout) = scene.read_component::<ComponentKnockout, _, _>(tank, Clone::clone) else {
        return Vec::new();
    };
    let state = knockout.state();
    let left = |spent: f32, whole: f32| (1.0 - spent / whole.max(1e-3)).clamp(0.0, 1.0);
    let status = |icon, color, left| Status { icon, color, left };
    let mut all = Vec::new();
    match state.stance {
        Stance::KnockedDown { elapsed } => {
            all.push(status("down", HELD, left(elapsed, knockout.recovery_time)));
        }
        Stance::Righting { elapsed } => {
            all.push(status("up", HELD, left(elapsed, knockout.righting_time)));
        }
        Stance::Hooked => {
            let time = scene
                .objects_with::<ComponentTankAbilities>()
                .find_map(|other| {
                    scene
                        .read_component::<ComponentTankAbilities, _, _>(other, |a| match a.hook {
                            Hook::Latched { target, .. } if target.id() == scene.uuid(tank) => {
                                a.hook_time_left()
                            }
                            _ => None,
                        })
                        .flatten()
                });
            all.push(status("hook", HELD, time.unwrap_or(1.0)));
        }
        Stance::KnockedOut { .. } => return all,
        Stance::Upright if state.is_invulnerable() => {
            let share = state.invulnerable / knockout.respawn_invulnerability.max(1e-3);
            all.push(status("star", BLUE, share));
        }
        Stance::Upright if state.is_immune() => {
            let share = state.immunity / knockout.immunity_time.max(1e-3);
            all.push(status("star", BLUE, share));
        }
        Stance::Upright => {}
    }
    let id = scene.uuid(tank);
    for object in scene.objects_with::<ComponentTether>() {
        let life = scene
            .read_component::<ComponentTether, _, _>(object, |tether| {
                (tether.a.id() == id || tether.b.id() == id).then_some(tether.life)
            })
            .flatten();
        let whole = ComponentTankGadgets::default().tether_life;
        all.extend(life.map(|life| status("tether", TIED, life / whole)));
    }
    for object in scene.objects_with::<ComponentStickyBomb>() {
        let fuse = scene
            .read_component::<ComponentStickyBomb, _, _>(object, |bomb| {
                let carried = bomb.carrier.is_some_and(|carrier| carrier.id() == id);
                carried.then_some(bomb.fuse)
            })
            .flatten();
        let whole = ComponentTankGadgets::default().sticky_fuse;
        all.extend(fuse.map(|fuse| status("sticky", RED, fuse / whole)));
    }
    all
}

/// The guns, the dash and the abilities, each with its key.
fn controls(scene: &Scene, player: GameObject, u: f32) -> Element {
    let stance = scene
        .read_component::<ComponentKnockout, _, _>(player, |k| k.state.stance)
        .unwrap_or_default();
    let upright = stance == Stance::Upright;
    let tumbling = matches!(stance, Stance::KnockedDown { .. });
    // Rapid fire counts a reload down faster than time runs.
    let rate = powerups::fire_rate(scene, player);
    let guns = scene
        .read_component::<ComponentTankGuns, _, _>(player, |guns| *guns)
        .map(|guns| {
            let tiles = Gun::ALL
                .into_iter()
                .zip(["1", "2", "3", "4"])
                .map(|(gun, key)| {
                    let load = guns.load(gun);
                    let reload = guns.tuning(gun).reload.max(1e-3);
                    Tile {
                        key,
                        icon: gun_icon(gun),
                        count: load.total.filter(|total| *total > 0),
                        wait: load.reload / rate,
                        filled: (load.reload > 0.0).then(|| 1.0 - load.reload / reload),
                        selected: guns.state.current == gun,
                        faded: !load.is_held(),
                        ..Default::default()
                    }
                    .element(u)
                });
            row_of(tiles, u)
        });
    let abilities = scene
        .read_component::<ComponentTankAbilities, _, _>(player, |a| *a)
        .map(|a| {
            let gadgets = scene.read_component::<ComponentTankGadgets, _, _>(player, |g| *g);
            let dash = dash_tile(scene, player, &a, upright, tumbling);
            let slots = a
                .slots()
                .into_iter()
                .zip(["Q", "E", "R"])
                .map(|(ability, key)| {
                    let usable = upright || tumbling && ability.works_tumbling();
                    ability_tile(scene, player, &a, gadgets.as_ref(), ability, key, usable)
                });
            row_of(
                std::iter::once(dash)
                    .chain(slots)
                    .map(|tile| tile.element(u)),
                u,
            )
        });
    row().gap(20.0 * u).children(guns).children(abilities)
}

/// How far back something is with `wait` seconds of `cooldown` left.
fn filled(wait: f32, cooldown: f32) -> Option<f32> {
    (wait > 0.0).then(|| (1.0 - wait / cooldown.max(1e-3)).clamp(0.0, 1.0))
}

fn dash_tile(
    scene: &Scene,
    player: GameObject,
    a: &ComponentTankAbilities,
    upright: bool,
    tumbling: bool,
) -> Tile {
    let all = drive::dodges(scene, player);
    let dodges = a.dodges_left(all);
    // Until the next dodge is back.
    let next = if dodges > 0 || a.dodge_cooldown <= 0.0 {
        0.0
    } else {
        a.dodge_cooldown_remaining - a.dodge_cooldown * (all - 1) as f32
    };
    let (wait, cooldown) = if tumbling {
        (
            a.boost_cooldown_remaining.max(next),
            a.boost_cooldown.max(a.dodge_cooldown),
        )
    } else {
        (next, a.dodge_cooldown)
    };
    Tile {
        key: "Shift",
        icon: "dash",
        name: Some(if tumbling { "Boost" } else { "Dash" }),
        charges: (upright && all > 1).then(|| (a.dodges_back(all), all)),
        wait,
        filled: filled(wait, cooldown),
        faded: !upright && !tumbling,
        ..Default::default()
    }
}

fn ability_tile(
    scene: &Scene,
    player: GameObject,
    a: &ComponentTankAbilities,
    gadgets: Option<&ComponentTankGadgets>,
    ability: Ability,
    key: &'static str,
    usable: bool,
) -> Tile {
    let (wait, cooldown) = match ability {
        Ability::Hook => (a.hook_cooldown_remaining, a.hook_cooldown),
        Ability::Boot => (a.boot_cooldown_remaining, a.boot_cooldown),
        Ability::Mine => (a.mine_cooldown_remaining, a.mine_cooldown),
        Ability::Well => (a.well_cooldown_remaining, a.well_cooldown),
        Ability::Block => scene
            .read_component::<ComponentKnockout, _, _>(player, |k| {
                (k.state.shield.broken, k.block_broken_time)
            })
            .unwrap_or_default(),
        gadget => gadget
            .gadget()
            .zip(gadgets)
            .map(|(gadget, all)| (all.wait(gadget), all.cooldown(gadget)))
            .unwrap_or_default(),
    };
    let mut filled = filled(wait, cooldown);
    let mut selected = false;
    if ability == Ability::Block && wait <= 0.0 {
        // The shield itself: how much of it is left.
        let (left, up) = scene
            .read_component::<ComponentKnockout, _, _>(player, |k| {
                (k.state.shield.left(&k.block()), k.state.is_blocking())
            })
            .unwrap_or((1.0, false));
        filled = (left < 1.0).then_some(left);
        selected = up && left >= 1.0;
    }
    if ability == Ability::Swap {
        selected = gadgets.is_some_and(|all| all.swap != SwapAim::Idle);
    }
    Tile {
        key,
        icon: ability_icon(ability),
        name: Some(ability.name()),
        wait,
        filled,
        selected,
        faded: !usable,
        ..Default::default()
    }
}

fn end_screen(scene: &Scene, player: GameObject, winner: u32, game: &Game, u: f32) -> Element {
    let own = team_of(scene, player) == Some(winner);
    let groups = TEAMS.map(|team| {
        let mut rows: Vec<_> = scene
            .objects_with::<ComponentKnockout>()
            .filter(|&tank| team_of(scene, tank) == Some(team))
            .map(|tank| {
                let tally = tally::of(scene, tank);
                let deaths = scene
                    .read_component::<ComponentKnockout, _, _>(tank, |k| k.state.knockouts)
                    .unwrap_or(0);
                (tank, tally.knockouts, deaths, tally.damage)
            })
            .collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then(b.3.total_cmp(&a.3)));
        let rows = rows
            .into_iter()
            .map(|(tank, knockouts, deaths, damage)| TableRow {
                name: name_of(scene, player, tank),
                values: vec![
                    knockouts.to_string(),
                    deaths.to_string(),
                    format!("{damage:.0}"),
                ],
                own: tank == player,
            })
            .collect();
        (team_color(Some(team)), rows)
    });
    let title = if own { "Victory" } else { "Defeat" };
    let scores = game.points.map(|points| format!("{:.0}", points.floor()));
    let buttons = [
        menu_button(AGAIN_BUTTON, "Play again", Some("Enter"), true, u),
        menu_button(LEAVE_BUTTON, "Leave", Some("Esc"), false, u),
    ];
    let content = column()
        .gap(24.0 * u)
        .child(heading(title, Some(scores), u))
        .child(table(&["KOs", "Deaths", "Damage"], groups.into(), u))
        .child(row().gap(12.0 * u).children(buttons));
    screen(content, 960.0, u)
}

/// The meter's colour at `percent`.
pub(crate) fn meter_color(percent: f32) -> UiColor {
    METER_COLORS
        .iter()
        .rev()
        .find(|(from, _)| percent >= *from)
        .map_or(INK, |(_, color)| *color)
}

/// The hook line from the gun to the hook's head or the hooked tank: ink
/// outline, rope core and a head. While a tank is hooked the rope turns
/// from amber to red as the swing's time runs out, and frays at the end.
fn paint_hook_line(
    p: &mut Painter,
    scene: &Scene,
    projection: &Projection,
    abilities: &ComponentTankAbilities,
) {
    let Some(end) = abilities.hook_end(scene) else {
        return;
    };
    let (Some(a), Some(b)) = (
        projection.point(abilities.hook_origin),
        projection.point(end),
    ) else {
        return;
    };
    let Some(left) = abilities.hook_time_left() else {
        p.line(a, b, INK, 7.0);
        p.line(a, b, ROPE, 3.0);
        p.circle(b.0, b.1, 8.0, INK);
        p.circle(b.0, b.1, 5.0, ROPE);
        return;
    };
    let core = RED.lerp(AMBER, left);
    let width = 3.0 + 2.5 * left;
    if left > 0.3 {
        p.line(a, b, INK, width + 5.0);
        p.line(a, b, core, width);
    } else {
        // Fraying: the line breaks into strands that jitter apart.
        let strands = 3;
        let spread = (0.3 - left) * 30.0;
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = (dx * dx + dy * dy).sqrt().max(1e-3);
        let (nx, ny) = (-dy / length, dx / length);
        for strand in 0..strands {
            let offset = (strand as f32 - 1.0) * spread * 0.5;
            let mid = (
                (a.0 + b.0) * 0.5 + nx * offset * 2.0,
                (a.1 + b.1) * 0.5 + ny * offset * 2.0,
            );
            p.line(a, mid, INK, 4.0);
            p.line(mid, b, INK, 4.0);
            p.line(a, mid, core, 2.0);
            p.line(mid, b, core, 2.0);
        }
    }
    p.circle(b.0, b.1, 9.0, INK);
    p.circle(b.0, b.1, 6.0, core);
}

/// The spring boot: a zigzag spring from the tank to a big boot, toe first,
/// both inked. Winding up, the spring compresses tight against the tank.
fn paint_boot(p: &mut Painter, projection: &Projection, abilities: &ComponentTankAbilities) {
    let Some(view) = abilities.boot_view() else {
        return;
    };
    let direction = view.direction;
    let side = vec3(-direction.z, 0.0, direction.x);
    let (head, turns, coil) = match view.winding {
        // Compressing: the boot draws back towards the tank, coils packed.
        Some(t) => (
            view.origin + direction * (0.9 - 0.6 * t),
            6,
            COIL_RADIUS * 1.4,
        ),
        None => {
            let length = (view.head - view.origin).magnitude();
            (
                view.head,
                ((length * COILS_PER_METRE).ceil() as usize).max(1),
                COIL_RADIUS,
            )
        }
    };
    let origin = view.origin;
    let mut points = Vec::with_capacity(turns * 2 + 2);
    points.push(origin);
    for i in 0..turns * 2 {
        let t = (i as f32 + 0.5) / (turns * 2) as f32;
        let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
        points.push(origin + (head - origin) * t + side * coil * sign);
    }
    points.push(head);
    let screen: Vec<_> = points
        .iter()
        .filter_map(|&point| projection.point(point))
        .collect();
    if screen.len() != points.len() {
        return;
    }
    let steel = if view.winding.is_some() {
        AMBER
    } else {
        SPRING
    };
    for pair in screen.windows(2) {
        p.line(pair[0], pair[1], INK, 7.0);
    }
    for pair in screen.windows(2) {
        p.line(pair[0], pair[1], steel, 3.0);
    }
    // The boot, seen from above: a sole with a rounded toe pointing out
    // along the spring, and the shaft over its heel.
    let at = |forward: f32, across: f32| head + (direction * forward + side * across) * BOOT_SCALE;
    let outline = [
        at(-0.35, -0.38),
        at(0.55, -0.42),
        at(0.95, -0.25),
        at(1.05, 0.0),
        at(0.95, 0.25),
        at(0.55, 0.42),
        at(-0.35, 0.38),
        at(-0.5, 0.0),
    ];
    let sole: Option<Vec<_>> = outline
        .iter()
        .map(|&point| projection.point(point))
        .collect();
    let shaft: Option<Vec<_>> = [
        at(-0.45, -0.32),
        at(0.2, -0.34),
        at(0.2, 0.34),
        at(-0.45, 0.32),
    ]
    .iter()
    .map(|&point| projection.point(point + Vec3::y() * 0.5 * BOOT_SCALE))
    .collect();
    let (Some(sole), Some(shaft)) = (sole, shaft) else {
        return;
    };
    let grow = |points: &[(f32, f32)], by: f32| -> Vec<(f32, f32)> {
        let n = points.len() as f32;
        let cx = points.iter().map(|q| q.0).sum::<f32>() / n;
        let cy = points.iter().map(|q| q.1).sum::<f32>() / n;
        points
            .iter()
            .map(|&(x, y)| {
                let (dx, dy) = (x - cx, y - cy);
                let d = (dx * dx + dy * dy).sqrt().max(1e-3);
                (x + dx / d * by, y + dy / d * by)
            })
            .collect()
    };
    p.polygon(&grow(&sole, 3.0), INK);
    p.polygon(&sole, SOLE);
    p.polygon(&grow(&sole, -3.0), LEATHER);
    p.polygon(&grow(&shaft, 3.0), INK);
    p.polygon(&shaft, LEATHER);
}

/// The card over `tank` with its percentage, what acts on it above, and
/// under the player's own the ammo of the gun in use.
fn paint_tank(
    p: &mut Painter,
    scene: &Scene,
    projection: &Projection,
    player: GameObject,
    tank: GameObject,
    u: f32,
) {
    let Some(knockout) = scene.read_component::<ComponentKnockout, _, _>(tank, Clone::clone) else {
        return;
    };
    let state = knockout.state();
    if state.is_knocked_out() {
        return;
    }
    let Some((x, y)) = projection.over(hull_center(scene, tank), u) else {
        return;
    };
    let side = team_color(team_of(scene, tank));
    let value = format!("{:.0}%", state.percent);
    meter(p, x, y, value, meter_color(state.percent), side, u);
    if tank == player {
        let _ = scene.read_component::<ComponentTankGuns, _, _>(tank, |guns| {
            let gun = guns.state.current;
            let (load, tuning) = (guns.load(gun), guns.tuning(gun));
            let reload = (load.reload > 0.0).then(|| 1.0 - load.reload / tuning.reload.max(1e-3));
            ammo(p, x, y + 4.0 * u, load.ammo, tuning.magazine, reload, u);
        });
    } else {
        let all = statuses(scene, tank);
        let step = 42.0 * u;
        let first = x - step * (all.len().saturating_sub(1)) as f32 * 0.5;
        for (i, status) in all.into_iter().enumerate() {
            status.paint(p, first + i as f32 * step, y - 54.0 * u, 38.0 * u);
        }
    }
    let since_perfect = scene
        .read_component::<ComponentTankAbilities, _, _>(tank, |a| a.since_perfect)
        .unwrap_or(f32::INFINITY);
    // The newest callout only.
    let callouts = [
        ("Perfect", SKY, since_perfect),
        ("Slam", AMBER, knockout.since_slam),
        ("Launch", AMBER, knockout.since_launch),
    ];
    if let Some((text, color, age)) = callouts
        .into_iter()
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .filter(|callout| callout.2 < CALLOUT_TIME)
    {
        let y = y - 92.0 * u;
        popped(
            p,
            x,
            y,
            text,
            32.0,
            color,
            Anchor::Center,
            age,
            CALLOUT_TIME,
            u,
        );
    }
}

/// How long a callout over a tank shows, in seconds.
const CALLOUT_TIME: f32 = 0.9;

/// The player's hits: a marker on each tank hit, and what the hit added.
fn paint_marks(
    p: &mut Painter,
    scene: &Scene,
    projection: &Projection,
    player: GameObject,
    u: f32,
) {
    let marks = tally::of(scene, player).marks;
    let look = |mark: &Mark| match mark.kind {
        MarkKind::Hit if mark.damage < 10.0 => HitLook::Small,
        MarkKind::Hit => HitLook::Hit,
        MarkKind::Heavy => HitLook::Heavy,
        MarkKind::Perfect => HitLook::Perfect,
        MarkKind::Knockout => HitLook::Knockout,
        MarkKind::Blocked => HitLook::Blocked,
    };
    for (i, mark) in marks.iter().enumerate() {
        let same = |other: &&Mark| other.target.id() == mark.target.id();
        // A knocked out tank is gone from where it was hit.
        let target = mark
            .target
            .game_object(scene)
            .filter(|_| mark.kind != MarkKind::Knockout);
        // A hit on a tank the player does not see would give away where it is.
        if target.is_some_and(|target| !scene.is_visible(target)) {
            continue;
        }
        let bounds = target.and_then(|target| projection.visual_bounds(scene, target));
        let Some((x, y)) = hit_point(bounds, projection.point(mark.position)) else {
            continue;
        };
        if !marks[i + 1..].iter().any(|newer| same(&newer)) {
            marker(p, x, y, look(mark), mark.age, u);
        }
        if mark.kind == MarkKind::Knockout {
            let color = UiColor::rgba(255, 122, 108, 255);
            let life = tally::MARK_LIFETIME;
            popped(
                p,
                x,
                y - 54.0 * u,
                "KO",
                48.0,
                color,
                Anchor::Center,
                mark.age,
                life,
                u,
            );
            continue;
        }
        let below = marks[..i].iter().filter(same).count();
        let y = y - (56.0 + 48.0 * below as f32) * u;
        number(p, x + 52.0 * u, y, look(mark), mark.damage, mark.age, u);
    }
}

/// Who the player's swap takes: a ring round them while the key is down, and
/// rings closing in on both once it is let go.
fn paint_swap(p: &mut Painter, scene: &Scene, projection: &Projection, player: GameObject, u: f32) {
    let gadgets = scene.read_component::<ComponentTankGadgets, _, _>(player, |all| *all);
    let Some(gadgets) = gadgets else {
        return;
    };
    let (target, left) = match gadgets.swap {
        SwapAim::Aiming(Some(target)) => (target, 1.0),
        SwapAim::Locked { target, left } => (target, left / gadgets.swap_delay.max(1e-3)),
        _ => return,
    };
    let target = GameObjectRef::new(target).game_object(scene);
    // A locked one can get out of the player's sight before the swap.
    let Some(target) = target.filter(|&target| scene.is_visible(target)) else {
        return;
    };
    let center = |tank| hull_center(scene, tank);
    let line = SKY.with_alpha(0.7);
    world_line(p, projection, center(player), center(target), line, 4.0 * u);
    let locked = matches!(gadgets.swap, SwapAim::Locked { .. });
    let radius = 1.4 + 1.2 * left;
    for tank in [target, player].into_iter().take(1 + usize::from(locked)) {
        let points: Option<Vec<_>> = (0..32)
            .map(|i| {
                let angle = i as f32 / 32.0 * std::f32::consts::TAU;
                projection.point(center(tank) + vec3(angle.sin(), 0.0, angle.cos()) * radius)
            })
            .collect();
        if let Some(points) = points {
            p.polygon(&points, SKY.with_alpha(0.3));
        }
        ring(p, projection, center(tank), radius, 1.0, INK, 10.0 * u);
        ring(p, projection, center(tank), radius, 1.0, SKY, 6.0 * u);
    }
}

/// The shield a blocking tank holds up, smaller the more it has taken.
fn paint_shield(p: &mut Painter, scene: &Scene, projection: &Projection, tank: GameObject) {
    let left = scene
        .read_component::<ComponentKnockout, _, _>(tank, |k| {
            k.state
                .is_blocking()
                .then(|| k.state.shield.left(&k.block()))
        })
        .flatten();
    let Some(left) = left else {
        return;
    };
    let radius = SHIELD_RADIUS * (0.6 + 0.4 * left);
    let center = hull_center(scene, tank);
    let points: Option<Vec<_>> = (0..32)
        .map(|i| {
            let angle = i as f32 / 32.0 * std::f32::consts::TAU;
            projection.point(center + vec3(angle.sin(), 0.0, angle.cos()) * radius)
        })
        .collect();
    let color = bright(team_of(scene, tank));
    if let Some(points) = points {
        p.polygon(&points, color.with_alpha(0.35));
    }
    ring(p, projection, center, radius, 1.0, INK, 8.0);
    ring(p, projection, center, radius, 1.0, color, 5.0);
}

fn team_color(team: Option<u32>) -> UiColor {
    match team {
        Some(team) if team == TEAMS[0] => BLUE,
        Some(team) if team == TEAMS[1] => RED,
        _ => GREY,
    }
}

/// A team's colour where it has to show on the ground or on its own colour.
fn bright(team: Option<u32>) -> UiColor {
    match team {
        Some(team) if team == TEAMS[0] => UiColor::rgba(61, 123, 200, 255),
        Some(team) if team == TEAMS[1] => UiColor::rgba(222, 82, 68, 255),
        _ => PAPER,
    }
}

/// A line round `center` on the ground, `share` of the way round.
fn ring(
    p: &mut Painter,
    projection: &Projection,
    center: Vec3,
    radius: f32,
    share: f32,
    color: UiColor,
    width: f32,
) {
    arc(p, projection, center, radius, 0.0..share, color, width);
}

/// The part of a [`ring`] between two shares of the way round.
fn arc(
    p: &mut Painter,
    projection: &Projection,
    center: Vec3,
    radius: f32,
    part: std::ops::Range<f32>,
    color: UiColor,
    width: f32,
) {
    let share = part.end - part.start;
    let steps = ((40.0 * share).ceil() as usize).max(1);
    let points: Vec<_> = (0..=steps)
        .map(|i| {
            let way = part.start + i as f32 / steps as f32 * share;
            let angle = way * std::f32::consts::TAU;
            projection.point(center + vec3(angle.sin(), 0.0, angle.cos()) * radius)
        })
        .collect();
    for pair in points.windows(2) {
        if let (Some(a), Some(b)) = (pair[0], pair[1]) {
            p.line(a, b, color, width);
        }
    }
}

/// Each zone's ring on the ground in its owner's colour, with its taker's
/// closing over it.
fn paint_zones(p: &mut Painter, scene: &Scene, projection: &Projection, u: f32) {
    for (zone, center) in zones(scene) {
        let Some(zone) = scene.read_component::<ComponentCaptureZone, _, _>(zone, |zone| *zone)
        else {
            continue;
        };
        let center = center + Vec3::y() * 0.1;
        let owner = if zone.state.contested {
            AMBER
        } else {
            bright(zone.state.owner)
        };
        let points: Option<Vec<_>> = (0..40)
            .map(|i| {
                let angle = i as f32 / 40.0 * std::f32::consts::TAU;
                projection.point(center + vec3(angle.sin(), 0.0, angle.cos()) * zone.radius)
            })
            .collect();
        if let Some(points) = points {
            p.polygon(&points, owner.with_alpha(0.14));
        }
        ring(p, projection, center, zone.radius, 1.0, owner, 5.0 * u);
        if zone.state.progress > 0.0 {
            let color = bright(zone.state.taker);
            let share = zone.state.progress;
            ring(p, projection, center, zone.radius, share, color, 9.0 * u);
        }
    }
}

/// Each gun and powerup lying about by its icon, or how far it is back in its
/// ring. The next powerup shows beside the seconds until it is there.
fn paint_pickups(p: &mut Painter, scene: &Scene, projection: &Projection, u: f32) {
    for object in scene.objects_with::<ComponentPickup>() {
        let Some(pickup) = scene.read_component::<ComponentPickup, _, _>(object, |p| *p) else {
            continue;
        };
        let center = scene.world_transform(object).position + Vec3::y() * 0.1;
        let there = filled(pickup.wait, pickup.respawn_time).unwrap_or(1.0);
        let faint = PAPER.with_alpha(0.35);
        ring(p, projection, center, pickup.radius, 1.0, faint, 5.0 * u);
        ring(p, projection, center, pickup.radius, there, PAPER, 5.0 * u);
        let waits = pickup.wait > 0.0;
        if waits && pickup.gives == Gives::Gun {
            continue;
        }
        if let Some((x, y)) = projection.point(center + Vec3::y() * 2.2) {
            let (w, h) = (if waits { 78.0 } else { 44.0 } * u, 36.0 * u);
            p.card(x - w * 0.5, y - h, w, h, 8.0 * u);
            let (icon, color) = match pickup.gives {
                Gives::Gun => (gun_icon(pickup.gun), INK),
                Gives::Powerup => powerup_look(pickup.powerup),
            };
            let side = if waits { 18.0 * u } else { 0.0 };
            p.icon(icon, x - side, y - h * 0.5, 26.0 * u, color);
            if waits {
                let seconds = format!("{:.0}", pickup.wait.ceil());
                p.middle(x + side, y - h * 0.5, seconds, 20.0 * u, INK);
            }
        }
    }
}

/// A thin ring round `tank` while it has powerups, in equal parts of their
/// colours. How long each lasts is for the tank's own player alone.
fn paint_auras(p: &mut Painter, scene: &Scene, projection: &Projection, tank: GameObject, u: f32) {
    let active: Vec<_> = scene
        .read_component::<ComponentTankPowerups, _, _>(tank, |powerups| {
            powerups.active().map(|(powerup, _)| powerup).collect()
        })
        .unwrap_or_default();
    let center = scene.world_transform(tank).position + Vec3::y() * 0.1;
    let share = 1.0 / active.len() as f32;
    for (i, powerup) in active.into_iter().enumerate() {
        let [red, green, blue, _] = powerup.glow().to_array();
        let color = UiColor::rgba(red, green, blue, 255).with_alpha(0.85);
        let part = i as f32 * share..(i + 1) as f32 * share;
        arc(p, projection, center, 2.0, part, color, 3.5 * u);
    }
}

/// An open well's rings closing in on it, faster as it runs out.
fn paint_wells(p: &mut Painter, scene: &Scene, projection: &Projection) {
    for object in scene.objects_with::<ComponentGravityWell>() {
        let Some(well) = scene.read_component::<ComponentGravityWell, _, _>(object, |well| *well)
        else {
            continue;
        };
        if !well.is_open() || !scene.is_visible(object) {
            continue;
        }
        let progress = well.progress();
        let ground = well.to - Vec3::y() * 0.9;
        ring(p, projection, ground, well.radius, 1.0, WELL, 3.0);
        for i in 0..3 {
            let phase = (progress * (3.0 + 3.0 * progress) + i as f32 / 3.0).fract();
            let radius = well.radius * (1.0 - phase);
            let color = WELL.with_alpha(0.25 + 0.6 * phase);
            ring(p, projection, ground, radius, 1.0, color, 5.0);
        }
    }
}

/// The bounce pads' rings and the way they throw, the tethers, and the fuse
/// of each sticky bomb no tank carries.
fn paint_gadgets(p: &mut Painter, scene: &Scene, projection: &Projection, u: f32) {
    let seen = |object: &GameObject| scene.is_visible(*object);
    for object in scene.objects_with::<ComponentBouncePad>().filter(seen) {
        let Some(pad) = scene.read_component::<ComponentBouncePad, _, _>(object, |pad| *pad) else {
            continue;
        };
        let at = scene.world_transform(object).position + Vec3::y() * 0.2;
        ring(p, projection, at, pad.radius, 1.0, AMBER, 4.0);
        let way = vec3(pad.throw.x, 0.0, pad.throw.z).normalize();
        let side = vec3(way.z, 0.0, -way.x) * 0.6;
        let tip = at + way * (pad.radius + 1.6);
        world_line(p, projection, at + way * pad.radius, tip, AMBER, 5.0);
        for wing in [side, -side] {
            world_line(p, projection, tip - way * 0.7 + wing, tip, AMBER, 5.0);
        }
    }
    for object in scene.objects_with::<ComponentTether>() {
        let ends = scene
            .read_component::<ComponentTether, _, _>(object, |tether| (tether.a, tether.b))
            .and_then(|(a, b)| a.game_object(scene).zip(b.game_object(scene)));
        if let Some((a, b)) = ends.filter(|(a, b)| seen(a) && seen(b)) {
            let (a, b) = (hull_center(scene, a), hull_center(scene, b));
            world_line(p, projection, a, b, INK, 9.0);
            world_line(p, projection, a, b, WELL, 5.0);
        }
    }
    for object in scene.objects_with::<ComponentStickyBomb>().filter(seen) {
        let fuse = scene
            .read_component::<ComponentStickyBomb, _, _>(object, |b| {
                b.carrier.is_none().then_some(b.fuse)
            })
            .flatten();
        let at = scene.world_transform(object).position + Vec3::y() * 0.8;
        if let Some((fuse, (x, y))) = fuse.zip(projection.point(at)) {
            let left = fuse / ComponentTankGadgets::default().sticky_fuse;
            let status = Status {
                icon: "sticky",
                color: RED,
                left,
            };
            status.paint(p, x, y - 30.0 * u, 38.0 * u);
        }
    }
}

/// The line a charging gun is about to shoot along, brighter as it charges.
fn paint_charge(p: &mut Painter, scene: &Scene, projection: &Projection, tank: GameObject) {
    let Some((charged, tuning)) = scene
        .read_component::<ComponentTankGuns, _, _>(tank, |guns| {
            let tuning = *guns.tuning(guns.state.current);
            guns.state.charging.map(|charged| (charged, tuning))
        })
        .flatten()
    else {
        return;
    };
    let Some((from, heading)) = muzzle(scene, tank) else {
        return;
    };
    let share = (charged / tuning.charge.max(1e-3)).clamp(0.0, 1.0);
    let reach = wall_distance(scene, from, heading, tuning.range).unwrap_or(tuning.range);
    // Drawn in pieces, for the far end may be behind the camera.
    let color = team_color(team_of(scene, tank)).with_alpha(0.25 + 0.6 * share);
    world_line(
        p,
        projection,
        from,
        from + heading * reach,
        color,
        2.0 + 3.0 * share,
    );
    if let Some((x, y)) = projection.point(from) {
        p.circle(x, y, 4.0 + 8.0 * share, color);
    }
}

/// A straight line through the world, as far as the camera sees it.
fn world_line(
    p: &mut Painter,
    projection: &Projection,
    from: Vec3,
    to: Vec3,
    color: UiColor,
    width: f32,
) {
    let points: Vec<_> = (0..=8)
        .map(|i| projection.point(from.lerp(&to, i as f32 / 8.0)))
        .collect();
    for pair in points.windows(2) {
        if let (Some(a), Some(b)) = (pair[0], pair[1]) {
            p.line(a, b, color, width);
        }
    }
}

/// Rail shots and blasts, fading out.
fn paint_flashes(p: &mut Painter, scene: &Scene, projection: &Projection, sight: &TankVision) {
    for object in scene.objects_with::<ComponentFlash>() {
        let Some(flash) = scene.read_component::<ComponentFlash, _, _>(object, |flash| *flash)
        else {
            continue;
        };
        // Only a beam has a length.
        let seen = match flash.kind {
            FlashKind::Beam => sight.sees_any(ground(flash.from), ground(flash.to)),
            _ => sight.visible(ground(flash.from)),
        };
        if !seen || sight.conceals(flash.gives_away) {
            continue;
        }
        let t = (flash.age / flash.duration.max(1e-3)).clamp(0.0, 1.0);
        let fade = 1.0 - t;
        match flash.kind {
            FlashKind::Beam => {
                let (from, to) = (flash.from, flash.to);
                let width = 22.0 * fade * fade;
                world_line(
                    p,
                    projection,
                    from,
                    to,
                    SKY.with_alpha(fade * 0.6),
                    width + 8.0,
                );
                world_line(p, projection, from, to, WHITE.with_alpha(fade), width);
            }
            FlashKind::Perfect => {
                let radius = flash.radius * (0.4 + 0.9 * t);
                for i in 0..8 {
                    let angle = i as f32 / 8.0 * std::f32::consts::TAU;
                    let ray = vec3(angle.sin(), 0.0, angle.cos());
                    let from = flash.from + ray * radius * 0.45;
                    let to = flash.from + ray * radius * if i % 2 == 0 { 1.5 } else { 1.0 };
                    world_line(p, projection, from, to, WHITE.with_alpha(fade), 9.0 * fade);
                }
                ring(
                    p,
                    projection,
                    flash.from,
                    radius,
                    1.0,
                    SKY.with_alpha(fade),
                    10.0 * fade,
                );
            }
            FlashKind::Blast => {
                let radius = flash.radius * (1.0 - fade * fade * fade);
                let at = flash.from;
                ring(
                    p,
                    projection,
                    at,
                    radius,
                    1.0,
                    AMBER.with_alpha(fade),
                    3.0 + 13.0 * fade,
                );
                ring(
                    p,
                    projection,
                    at,
                    radius * 0.7,
                    1.0,
                    WHITE.with_alpha(fade * 0.7),
                    5.0 * fade,
                );
            }
        }
    }
}

/// The streak a hooked tank leaves behind it on its circle.
fn paint_swing(
    p: &mut Painter,
    scene: &Scene,
    projection: &Projection,
    tank: GameObject,
    abilities: &ComponentTankAbilities,
) {
    let Some((swing, _)) = abilities.hook_swing() else {
        return;
    };
    let center = scene.world_transform(tank).position + Vec3::y();
    let point = |back: f32| {
        let angle = swing.angle - swing.angular_speed * 0.18 * back;
        projection.point(center + vec3(angle.cos(), 0.0, angle.sin()) * swing.radius)
    };
    for i in 0..10 {
        let back = i as f32 / 10.0;
        if let (Some(a), Some(b)) = (point(back), point(back + 0.1)) {
            p.line(
                a,
                b,
                WHITE.with_alpha(0.55 * (1.0 - back)),
                16.0 * (1.0 - back) + 2.0,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{meter_color, INK, RED};

    #[test]
    fn the_meter_turns_from_calm_to_danger() {
        assert_eq!(meter_color(0.0), INK);
        assert_ne!(meter_color(60.0), meter_color(49.0));
        assert_ne!(meter_color(100.0), meter_color(99.0));
        assert_eq!(meter_color(200.0), RED);
    }
}
