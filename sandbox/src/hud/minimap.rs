//! A top-down map of the arena, drawn from world positions each frame.

use super::paint::{Painter, BLUE, GREY, INK, PAPER, RED, WHITE};
use super::pieces::{card, painted};
use crate::combat::same_side;
use crate::health::ComponentHealth;
use crate::projectile::ComponentProjectileTarget;
use crate::sentry::ComponentSentry;
use crate::spawn::ComponentRespawnState;
use crate::tank::ComponentTankController;
#[cfg(test)]
use crate::vision::arena_geometry;
use crate::vision::fog_of_war::{FogOfWarSight, FogOfWarViewer};
use crate::vision::line_of_sight::{ring_contains, GroundRect};
use crate::vision::sight::{sight_rays, tank_sight};
use crate::vision::{ground, TankVision, VisionFrame};
use calyx_engine::scene::{GameObject, Scene};
use calyx_engine::ui::{
    container, Border, CornerRadius, EdgeInsets, Element, PaintCommand, UiColor, UiPoint, UiRect,
    UiSize,
};
use calyx_engine::utils::Uuid;
use calyx_engine::water::WaterPath;
use nalgebra_glm::{vec2, Vec2};
use std::sync::{Arc, Mutex};

/// Half the side of the square the map shows when the scene has no arena,
/// in metres, centred on the player.
const UNBOUNDED_HALF_EXTENT: f32 = 25.0;
/// How far the map reaches from the player, in multiples of the player's
/// vision range: far enough to show the arena past what the main view
/// already shows.
const MAP_REACH: f32 = 3.0;
/// The ground, before the dark over what is out of sight.
const LAND: UiColor = UiColor::rgba(174, 196, 138, 255);
/// What lies past the arena's edge.
const OUTSIDE: UiColor = UiColor::rgba(146, 163, 116, 255);
/// How dark the ground out of sight is: enough to tell, while a route over it
/// still reads.
const FOG_OPACITY: f32 = 0.3;
/// How many sight rays the map traces, and how many rings shade each.
const RAYS: usize = 240;
const RINGS: usize = 12;
const WATER: UiColor = UiColor::rgba(127, 180, 204, 255);
const BANK: UiColor = UiColor::rgba(86, 137, 161, 255);
const BRIDGE_DECK: UiColor = UiColor::rgba(192, 138, 62, 255);
const BRIDGE_RAIL: UiColor = UiColor::rgba(133, 90, 34, 255);
const BLOCK: UiColor = UiColor::rgba(136, 136, 119, 255);
const BLOCK_EDGE: UiColor = UiColor::rgba(98, 99, 86, 255);

/// Which part of the ground the map shows, and which way it faces.
///
/// Ground positions are `(x, z)`. `right` and `up` are the unit ground
/// directions that point right and up on the map, and `half_extent` is how
/// far the map reaches from `center` along each of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MinimapView {
    pub center: Vec2,
    pub half_extent: Vec2,
    pub right: Vec2,
    pub up: Vec2,
}

impl MinimapView {
    /// A view whose map right is `right`, a unit ground direction; map up is
    /// the ground direction a quarter turn from it.
    pub fn facing(center: Vec2, half_extent: Vec2, right: Vec2) -> Self {
        Self {
            center,
            half_extent,
            right,
            up: vec2(-right.y, right.x),
        }
    }

    /// A view centred on the ground rectangle `area` that fits all of it.
    pub fn fitting(area: GroundRect, right: Vec2) -> Self {
        let mut view = Self::facing(area.center, Vec2::zeros(), right);
        let [a, b] = area.half_axes;
        view.half_extent = vec2(
            a.dot(&view.right).abs() + b.dot(&view.right).abs(),
            a.dot(&view.up).abs() + b.dot(&view.up).abs(),
        );
        view
    }

    /// Map pixels per metre for a map drawn in `rect`; the map keeps its
    /// aspect and fits the whole view.
    pub fn scale(&self, rect: UiRect) -> f32 {
        let x = rect.width() / (2.0 * self.half_extent.x).max(f32::EPSILON);
        let y = rect.height() / (2.0 * self.half_extent.y).max(f32::EPSILON);
        x.min(y)
    }

    /// Where the ground position `world` falls on a map drawn in `rect`.
    pub fn map_point(&self, world: Vec2, rect: UiRect) -> UiPoint {
        let offset = world - self.center;
        let scale = self.scale(rect);
        let center = rect_center(rect);
        UiPoint::new(
            center.x + offset.dot(&self.right) * scale,
            center.y - offset.dot(&self.up) * scale,
        )
    }

    /// The ground direction `direction` as a map direction, y down.
    pub fn map_direction(&self, direction: Vec2) -> Vec2 {
        vec2(direction.dot(&self.right), -direction.dot(&self.up))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlipKind {
    Player,
    Tank,
    Sentry,
    Target,
}

/// Something the map marks: where it is on the ground and, for tanks, the
/// ground direction its hull faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MinimapBlip {
    pub kind: BlipKind,
    pub position: Vec2,
    pub heading: Option<Vec2>,
    pub friendly: bool,
    /// The object the blip marks.
    pub id: Uuid,
    /// How present fog of war leaves the object, from 0 to 1, as its
    /// [`crate::vision::FogState::presence`]; `None` when fog has not looked
    /// at it, and the map's vision decides alone.
    pub presence: Option<f32>,
}

/// Everything the map draws, read from the scene.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MinimapState {
    pub view: MinimapView,
    /// The playable area's edge, as one closed ring; empty without an arena.
    pub edge: Vec<Vec2>,
    /// Each wall-height block of cover.
    pub cover: Vec<GroundRect>,
    /// The creek and its branches.
    pub water: Vec<WaterPath>,
    /// Each bridge's deck, its rails along the ends of its first half-axis.
    pub bridges: Vec<GroundRect>,
    pub blips: Vec<MinimapBlip>,
    pub player_position: Vec2,
    /// How far the player sees, which sets how far the map reaches.
    pub vision_range: f32,
    /// What the player sees; the main view hides and darkens by the
    /// same vision.
    pub vision: TankVision,
    /// The player's sight as the main view's fog of war shows it, which the
    /// map lights.
    pub sight: FogOfWarSight,
}

/// [`minimap_state_from`] over the arena and tanks as they are now.
#[cfg(test)]
pub(crate) fn minimap_state(scene: &Scene, player: GameObject) -> MinimapState {
    minimap_state_from(scene, player, &VisionFrame::read(scene))
}

/// Reads the map of the scene `player`'s HUD shows: the arena of `frame`,
/// facing the way `player`'s camera does, and every tank, sentry and live
/// target, with what `player` sees now over `frame`'s arena.
pub(crate) fn minimap_state_from(
    scene: &Scene,
    player: GameObject,
    frame: &VisionFrame,
) -> MinimapState {
    let right = camera_right(scene, player).unwrap_or_else(|| vec2(1.0, 0.0));
    let (view, edge, cover, water, bridges) = match &frame.arena {
        Some(arena) => (
            MinimapView::fitting(arena.floor, right),
            arena.edge.clone(),
            arena.cover.clone(),
            arena.water.clone(),
            arena.bridges.clone(),
        ),
        None => (
            MinimapView::facing(
                ground(scene.world_transform(player).position),
                vec2(UNBOUNDED_HALF_EXTENT, UNBOUNDED_HALF_EXTENT),
                right,
            ),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        ),
    };

    let vision = frame.vision(scene, player);
    let mut blips: Vec<MinimapBlip> = crate::vision::units(scene)
        .into_iter()
        .filter_map(|object| blip(scene, player, object))
        .collect();
    // The player's chevron is painted last, over any blip it overlaps.
    blips.sort_by_key(|blip| blip.kind == BlipKind::Player);
    MinimapState {
        player_position: ground(scene.world_transform(player).position),
        vision_range: scene
            .read_component::<ComponentTankController, _, _>(player, |controller| {
                controller.vision_range
            })
            .unwrap_or(0.0)
            .max(0.0),
        sight: tank_sight(&vision),
        vision,
        view,
        edge,
        cover,
        water,
        bridges,
        blips,
    }
}

fn blip(scene: &Scene, player: GameObject, object: GameObject) -> Option<MinimapBlip> {
    if scene
        .read_component::<ComponentHealth, _, _>(object, |health| health.dead)
        .unwrap_or(false)
    {
        return None;
    }
    let is_tank = scene.has::<ComponentTankController>(object);
    let kind = if is_tank {
        let alive = scene
            .read_component::<ComponentRespawnState, _, _>(object, |state| state.alive)
            .unwrap_or(true);
        if !alive {
            return None;
        }
        if object == player {
            BlipKind::Player
        } else {
            BlipKind::Tank
        }
    } else if scene.has::<ComponentSentry>(object) {
        BlipKind::Sentry
    } else if scene.has::<ComponentProjectileTarget>(object) {
        let dead = scene
            .read_component::<ComponentHealth, _, _>(object, |health| health.dead)
            .unwrap_or(false);
        if dead {
            return None;
        }
        BlipKind::Target
    } else {
        return None;
    };
    // Checked once the object is known to be a blip: walking the hierarchy
    // for every prop of the arena costs more than the rest of the map.
    if !scene.is_visible_in_hierarchy(object) {
        return None;
    }

    let transform = scene.world_transform(object);
    Some(MinimapBlip {
        id: scene.uuid(object),
        presence: None,
        friendly: object == player || same_side(scene, player, object),
        kind,
        position: ground(transform.position),
        heading: is_tank
            .then(|| ground(transform.forward()).try_normalize(f32::EPSILON))
            .flatten(),
    })
}

/// The ground direction that points right in `player`'s camera view.
fn camera_right(scene: &Scene, player: GameObject) -> Option<Vec2> {
    let camera = scene
        .read_component::<ComponentTankController, _, _>(player, |controller| controller.camera)?
        .game_object(scene)?;
    ground(scene.world_transform(camera).right()).try_normalize(f32::EPSILON)
}

fn rect_center(rect: UiRect) -> UiPoint {
    UiPoint::new(
        (rect.min.x + rect.max.x) * 0.5,
        (rect.min.y + rect.max.y) * 0.5,
    )
}

/// The map's outlines, traced again only when the arena changes.
/// Retains only the current geometry, independent of player/camera movement.
///
/// It also keeps the sight rays last cast, with the sight they were cast
/// for: casting every ray against the cover is most of what the map costs,
/// and the sight holds still while the player's tank does.
#[derive(Default)]
pub(crate) struct BoundaryCache {
    edge: Vec<Vec2>,
    /// The land in the water, each piece with its triangles.
    islands: Vec<(Vec<Vec2>, Vec<u32>)>,
    /// The ground inside the edge, as triangles of its points.
    land: Vec<u32>,
    cover: Vec<GroundRect>,
    edges: Vec<(Vec2, Vec2)>,
    water: Vec<WaterPath>,
    bridges: Vec<GroundRect>,
    banks: Vec<(Vec2, Vec2)>,
    rays: Option<(FogOfWarSight, Vec<Vec<f32>>)>,
}

/// How far, in metres, the edge or a block of cover moves before the map's
/// outline is traced again. Cover that creeps by a fraction of a millimetre
/// every frame, as a slowly scaled prop does, would otherwise retrace the
/// whole outline every frame for a change no map pixel shows.
const OUTLINE_TOLERANCE: f32 = 1e-3;

/// Whether `a` and `b` lie within [`OUTLINE_TOLERANCE`] of each other.
fn nearly_same(a: &GroundRect, b: &GroundRect) -> bool {
    nearly_at(a.center, b.center)
        && nearly_at(a.half_axes[0], b.half_axes[0])
        && nearly_at(a.half_axes[1], b.half_axes[1])
}

fn nearly_at(a: Vec2, b: Vec2) -> bool {
    (a - b).abs().max() <= OUTLINE_TOLERANCE
}

impl BoundaryCache {
    fn edges(&mut self, edge: &[Vec2], cover: &[GroundRect]) -> &[(Vec2, Vec2)] {
        let same_edge = self.edge.len() == edge.len()
            && self.edge.iter().zip(edge).all(|(&a, &b)| nearly_at(a, b));
        let same_cover = self.cover.len() == cover.len()
            && self.cover.iter().zip(cover).all(|(a, b)| nearly_same(a, b));
        if !same_edge || !same_cover {
            self.edges = playable_boundary(edge, cover);
            self.land = triangles(edge);
            // The banks end at the edge.
            self.water.clear();
            self.banks.clear();
            self.islands.clear();
            self.edge.clear();
            self.edge.extend_from_slice(edge);
            self.cover.clear();
            self.cover.extend_from_slice(cover);
        }
        &self.edges
    }

    /// The banks of `water` inside the edge last given to [`Self::edges`].
    fn banks(&mut self, water: &[WaterPath], bridges: &[GroundRect]) -> &[(Vec2, Vec2)] {
        if self.water != water || self.bridges != bridges {
            self.banks = creek_banks(&self.edge, water, bridges);
            self.water = water.to_vec();
            self.islands = water
                .iter()
                .flat_map(|path| &path.land)
                .map(|ring| (ring.clone(), triangles(ring)))
                .collect();
            self.bridges = bridges.to_vec();
        }
        &self.banks
    }

    /// The `count` sight rays of each of `sight`'s viewers, cast again only
    /// when `sight` changed since the last call.
    fn sight_rays(&mut self, sight: &FogOfWarSight, count: usize) -> &[Vec<f32>] {
        let current = self.rays.as_ref().is_some_and(|(cast_for, rays)| {
            cast_for == sight && rays.first().is_none_or(|ray| ray.len() == count)
        });
        if !current {
            self.rays = Some((sight.clone(), sight_rays(sight, count)));
        }
        self.rays.as_ref().map_or(&[], |(_, rays)| rays)
    }
}

/// Whether `point` lies inside the closed `ring`; always, without a ring.
fn within(ring: &[Vec2], point: Vec2) -> bool {
    ring.is_empty() || ring_contains(ring, point)
}

/// The shores of every river of `water` inside `edge`, broken where the
/// river opens into another and under the `bridges`.
fn creek_banks(edge: &[Vec2], water: &[WaterPath], bridges: &[GroundRect]) -> Vec<(Vec2, Vec2)> {
    let mut banks = Vec::new();
    for path in water {
        let sections = path.sections().unwrap_or_default();
        for pair in sections.windows(2) {
            for side in [1.0, -1.0] {
                let [a, b] = [pair[0], pair[1]]
                    .map(|section| section.center + section.normal * section.half_width * side);
                let mid = (a + b) * 0.5;
                if path.opening_depth(mid) <= 0.0
                    && within(edge, mid)
                    && !bridges.iter().any(|deck| deck.contains(mid))
                {
                    banks.push((a, b));
                }
            }
        }
    }
    for ring in water.iter().flat_map(|path| &path.land) {
        for (i, &a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            if !bridges.iter().any(|deck| deck.contains((a + b) * 0.5)) {
                banks.push((a, b));
            }
        }
    }
    banks
}

/// Boundary of the ground inside `edge` minus solid cover. Splitting
/// intersections and checking the free-space side removes shared tile edges
/// without assuming an axis-aligned grid.
fn playable_boundary(edge: &[Vec2], cover: &[GroundRect]) -> Vec<(Vec2, Vec2)> {
    let mut result = Vec::new();
    let mut rings: Vec<Vec<Vec2>> = cover.iter().map(|area| area.corners().to_vec()).collect();
    rings.push(edge.to_vec());
    let cross = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
    for (ring_index, ring) in rings.iter().enumerate() {
        for (i, &a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            let d = b - a;
            let Some(mut side) = vec2(-d.y, d.x).try_normalize(1e-6) else {
                continue;
            };
            // Free ground lies inside the edge and outside cover.
            let is_edge = ring_index == cover.len();
            if within(ring, (a + b) * 0.5 + side * 0.002) != is_edge {
                side = -side;
            }
            let mut cuts = vec![0.0, 1.0];
            for other in &rings {
                for (j, &c) in other.iter().enumerate() {
                    let e = other[(j + 1) % other.len()] - c;
                    let denom = cross(d, e);
                    if denom.abs() > 1e-6 {
                        let t = cross(c - a, e) / denom;
                        let u = cross(c - a, d) / denom;
                        if t > 0.0 && t < 1.0 && (-1e-5..=1.00001).contains(&u) {
                            cuts.push(t);
                        }
                    } else if cross(c - a, d).abs() < 1e-4 {
                        let t = (c - a).dot(&d) / d.norm_squared();
                        if t > 0.0 && t < 1.0 {
                            cuts.push(t);
                        }
                    }
                }
            }
            cuts.sort_by(f32::total_cmp);
            cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-5);
            for span in cuts.windows(2) {
                let mid = a + d * ((span[0] + span[1]) * 0.5) + side * 0.002;
                if within(edge, mid) && !cover.iter().any(|area| area.contains(mid)) {
                    result.push((a + d * span[0], a + d * span[1]));
                }
            }
        }
    }
    result
}

/// A ring the map marks on the ground, such as a capture zone.
#[derive(Clone, Copy)]
pub(crate) struct MapRing {
    pub center: Vec2,
    pub radius: f32,
    pub color: UiColor,
}

/// The map on its card, `side` points across.
pub(crate) fn map_element(
    state: MinimapState,
    rings: Vec<MapRing>,
    cache: Arc<Mutex<BoundaryCache>>,
    side: f32,
    u: f32,
) -> Element {
    let (line, radius) = (5.0 * u, 12.0 * u);
    let inner = side - 2.0 * line;
    let map = painted(inner, inner, move |p| {
        paint_map(p, &state, &rings, &cache, inner, u)
    });
    // What clips paints its border last, which rounds off the map's square
    // corners.
    let framed = container()
        .clip(true)
        .padding(EdgeInsets::all(line))
        .border(Border {
            color: PAPER,
            width: line,
        })
        .radius(CornerRadius::all(radius))
        .child(map);
    card(framed, radius)
}

/// The part of the triangles of `ring` cut from its corners: enough for an
/// arena's edge, which may bend inwards.
fn triangles(ring: &[Vec2]) -> Vec<u32> {
    let cross = |a: Vec2, b: Vec2, c: Vec2| {
        let (d, e) = (b - a, c - a);
        d.x * e.y - d.y * e.x
    };
    let area: f32 = (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            a.x * b.y - a.y * b.x
        })
        .sum();
    let turn = area.signum();
    let mut left: Vec<usize> = (0..ring.len()).collect();
    let mut indices = Vec::new();
    while left.len() > 2 {
        let n = left.len();
        let ear = (0..n).find(|&i| {
            let [a, b, c] = [left[(i + n - 1) % n], left[i], left[(i + 1) % n]];
            let corner = [ring[a], ring[b], ring[c]];
            cross(corner[0], corner[1], corner[2]) * turn > 0.0
                && !left.iter().any(|&other| {
                    ![a, b, c].contains(&other)
                        && (0..3).all(|side| {
                            cross(corner[side], corner[(side + 1) % 3], ring[other]) * turn >= 0.0
                        })
                })
        });
        // A ring that crosses itself has no ear left.
        let ear = ear.unwrap_or(0);
        let [a, b, c] = [left[(ear + n - 1) % n], left[ear], left[(ear + 1) % n]];
        indices.extend([a as u32, b as u32, c as u32]);
        left.remove(ear);
    }
    indices
}

/// Whether `path` is water the land lies in, not a creek through it.
fn is_sea(path: &WaterPath) -> bool {
    path.points.iter().any(|point| point.width > 40.0)
}

fn fill_water(p: &mut Painter, path: &WaterPath, placed: &impl Fn(&Vec2) -> UiPoint) {
    let sections = path.sections().unwrap_or_default();
    let shores = |section: &calyx_engine::water::WaterSection| {
        let reach = section.normal * section.half_width;
        [section.center + reach, section.center - reach]
    };
    let points: Vec<_> = sections.iter().flat_map(shores).collect();
    let rows = sections.len().saturating_sub(1) as u32;
    let indices = (0..rows)
        .flat_map(|i| {
            let at = i * 2;
            [at, at + 1, at + 3, at, at + 3, at + 2]
        })
        .collect();
    p.commands.push(PaintCommand::FillTriangleMesh {
        points: points.iter().map(placed).collect(),
        indices,
        color: WATER,
    });
}

/// The dark over the ground the player does not see, as ground points with a
/// colour each and the triangles between them: rings out along each of the
/// player's sight rays, clear near the tank and darkening with
/// distance as the main view's fog does, then full dark from where the ray
/// stops to past the map's corners, `extent` from its middle at `center`. All of the map
/// is dark while the player sees nothing.
fn fog_mesh(
    sight: Option<(&FogOfWarViewer, &Vec<f32>)>,
    center: Vec2,
    extent: f32,
) -> (Vec<Vec2>, Vec<UiColor>, Vec<u32>) {
    let dark = |light: f32| INK.with_alpha(FOG_OPACITY * (1.0 - light.clamp(0.0, 1.0)));
    let Some((viewer, rays)) = sight else {
        let points = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(x, y)| center + vec2(x, y) * extent * 1.5);
        return (points.to_vec(), vec![dark(0.0); 4], vec![0, 1, 2, 0, 2, 3]);
    };
    // The viewer may stand off the map's middle while its sight fades out.
    let past = (viewer.position - center).norm() + extent * 1.5;
    let count = rays.len();
    let mut points = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    // The rings in sight, the same end again in the dark, and the far end.
    let row = RINGS + 3;
    for i in 0..=count {
        let ray = i % count;
        let angle = ray as f32 * std::f32::consts::TAU / count as f32;
        let direction = vec2(angle.cos(), angle.sin());
        let length = rays[ray].min(viewer.fade_end).max(0.0);
        for ring in 0..=RINGS {
            let distance = length * ring as f32 / RINGS as f32;
            points.push(viewer.position + direction * distance);
            colors.push(dark(viewer.sight(distance)));
        }
        for distance in [length, past.max(length)] {
            points.push(viewer.position + direction * distance);
            colors.push(dark(0.0));
        }
        if i > 0 {
            for ring in 1..row {
                let b = (i * row + ring) as u32;
                let a = b - row as u32;
                indices.extend([a - 1, a, b, a - 1, b, b - 1]);
            }
        }
    }
    (points, colors, indices)
}

/// The map itself, `side` points across.
fn paint_map(
    p: &mut Painter,
    state: &MinimapState,
    rings: &[MapRing],
    cache: &Mutex<BoundaryCache>,
    side: f32,
    u: f32,
) {
    let ground_color = if state.edge.is_empty() { LAND } else { OUTSIDE };
    p.fill(0.0, 0.0, side, side, ground_color, 7.0 * u);
    let origin = p.origin;
    let rect = UiRect::from_min_size(UiPoint::ZERO, UiSize::new(side, side));
    let extent = state.vision_range.max(1.0) * MAP_REACH;
    let view = MinimapView::facing(
        state.player_position,
        vec2(extent, extent),
        state.view.right,
    );
    let mapped = |world: Vec2| {
        let point = view.map_point(world, rect);
        (point.x, point.y)
    };
    let scale = view.scale(rect);
    let mut cache = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cache.edges(&state.edge, &state.cover);
    let placed = |world: &Vec2| {
        let (x, y) = mapped(*world);
        UiPoint::new(origin.x + x, origin.y + y)
    };
    let (sea, creeks): (Vec<_>, Vec<_>) = state.water.iter().partition(|path| is_sea(path));
    for path in sea {
        fill_water(p, path, &placed);
    }
    cache.banks(&state.water, &state.bridges);
    // The land is what the sea leaves of it, or else all inside the edge.
    let mut fill_land = |ring: &[Vec2], indices: &[u32]| {
        p.commands.push(PaintCommand::FillTriangleMesh {
            points: ring.iter().map(placed).collect(),
            indices: indices.to_vec(),
            color: LAND,
        });
    };
    if !cache.islands.is_empty() {
        for (ring, indices) in &cache.islands {
            fill_land(ring, indices);
        }
    } else if !state.edge.is_empty() {
        fill_land(&state.edge, &cache.land);
    }
    // The creek and its bridges, whether in sight or not, so a route over
    // it can be planned from the map.
    for path in creeks {
        fill_water(p, path, &placed);
    }
    for &(a, b) in cache.banks(&state.water, &state.bridges) {
        p.line(mapped(a), mapped(b), BANK, 1.5 * u);
    }
    for block in &state.cover {
        p.polygon(&block.corners().map(mapped), BLOCK);
    }
    for &(a, b) in cache.edges(&state.edge, &state.cover) {
        p.line(mapped(a), mapped(b), BLOCK_EDGE, 1.5 * u);
    }
    for deck in &state.bridges {
        let [across, along] = deck.half_axes;
        let (from, to) = (deck.center - along, deck.center + along);
        let width = across.norm() * 2.0 * scale;
        p.line(mapped(from), mapped(to), BRIDGE_DECK, width);
        for side in [across, -across] {
            p.line(mapped(from + side), mapped(to + side), BRIDGE_RAIL, 1.5 * u);
        }
    }
    let rays = cache.sight_rays(&state.sight, RAYS);
    let (points, colors, indices) = fog_mesh(
        state.sight.viewers.first().zip(rays.first()),
        state.player_position,
        extent,
    );
    let points = points.into_iter().map(mapped).collect::<Vec<_>>();
    p.gradient(&points, &colors, &indices);
    for ring in rings {
        let (x, y) = mapped(ring.center);
        let radius = ring.radius * scale;
        p.arc(x, y, radius, 1.0, INK, 5.0 * u);
        p.arc(x, y, radius, 1.0, ring.color, 2.5 * u);
    }
    let seeing = state.vision.points();
    for blip in &state.blips {
        // An enemy fades in and out with fog, as it does in the main view.
        let opacity = if blip.friendly {
            1.0
        } else {
            let visible =
                !state.vision.concealed.contains(&blip.id) && seeing.visible(blip.position);
            blip.presence.unwrap_or(if visible { 1.0 } else { 0.0 })
        };
        if opacity <= 0.0 {
            continue;
        }
        let point = mapped(blip.position);
        if blip.kind == BlipKind::Player {
            let dir = view.map_direction(blip.heading.unwrap_or(vec2(0.0, 1.0)));
            let side = vec2(-dir.y, dir.x);
            // Concave chevron, split into two convex blade triangles.
            for (size, color) in [(14.0 * u, INK), (10.5 * u, WHITE)] {
                let at = |forward: f32, sideways: f32| {
                    (
                        point.0 + dir.x * forward * size + side.x * sideways * size,
                        point.1 + dir.y * forward * size + side.y * sideways * size,
                    )
                };
                for sign in [-1.0, 1.0] {
                    p.polygon(
                        &[at(1.0, 0.0), at(-0.75, sign * 0.7), at(-0.25, 0.0)],
                        color,
                    );
                }
            }
        } else {
            let color = match blip.kind {
                BlipKind::Target => GREY,
                _ if blip.friendly => BLUE,
                _ => RED,
            };
            p.circle(point.0, point.1, 7.0 * u, INK.with_alpha(opacity));
            p.circle(point.0, point.1, 5.5 * u, color.with_alpha(opacity));
        }
    }
}

#[cfg(test)]
mod tests;
