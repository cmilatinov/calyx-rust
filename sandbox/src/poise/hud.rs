//! PROTOTYPE (#610): the prototype's HUD. The zones and both teams' scores,
//! each tank's knockout meter as a percentage over it, the player's guns,
//! abilities and their cooldowns, and the tells: capture rings, rail shots,
//! blasts, the hook line, the spring boot and anchors.

use super::abilities::ComponentTankAbilities;
use super::domination::{zones, ComponentCaptureZone, ComponentDomination, Score, TEAMS};
use super::drive;
use super::gadgets::{
    ComponentBouncePad, ComponentStickyBomb, ComponentTankGadgets, ComponentTether, Gadget,
};
use super::guns::{muzzle, ComponentTankGuns, Gun};
use super::logic::Stance;
use super::pickups::ComponentGunPickup;
use super::well::ComponentGravityWell;
use super::{hull_center, team_of, wall_distance, ComponentFlash, ComponentKnockout, FlashKind};
use crate::hud::paint::{Painter, BLACK, CYAN, LIGHT, MUTED, RED};
use crate::hud::{finish_hud, Projection};
use crate::tank::ComponentTankController;
use calyx_engine::component::{component, ComponentHud, ComponentReadContext, HookTarget};
use calyx_engine::scene::{GameObject, Scene};
use calyx_engine::ui::{PaintCommand, TextAnchor, UiArena, UiColor, UiNodeHandle, UiRect};
use nalgebra_glm::{vec3, Vec3};

/// The prototype's signal colour: launches, the hook and ready abilities.
const AMBER: UiColor = UiColor::rgba(255, 178, 48, 255);
/// The hook line's rope.
const ROPE: UiColor = UiColor::rgba(222, 196, 150, 255);
/// The spring boot's leather and its sole.
const LEATHER: UiColor = UiColor::rgba(150, 86, 42, 255);
const SOLE: UiColor = UiColor::rgba(52, 38, 30, 255);
/// The spring's steel.
const SPRING: UiColor = UiColor::rgba(205, 214, 222, 255);
/// The anchor's tell.
const ANCHOR: UiColor = UiColor::rgba(120, 200, 255, 255);
/// The gravity well's tell.
const WELL: UiColor = UiColor::rgba(178, 108, 255, 255);
/// Coils of the boot's spring per metre it is stretched.
const COILS_PER_METRE: f32 = 2.2;
/// How many times its metre-and-a-half outline the boot is drawn.
const BOOT_SCALE: f32 = 1.6;
/// Half the width of the spring's coils, in metres.
const COIL_RADIUS: f32 = 0.28;
/// The radius of the anchor's ring round a tank, in metres.
const ANCHOR_RADIUS: f32 = 2.2;

/// The meter's colours, from calm to danger, at 0, 50, 100 and 150%.
const METER_COLORS: [(f32, [u8; 3]); 4] = [
    (0.0, [235, 242, 247]),
    (50.0, [255, 214, 64]),
    (100.0, [255, 138, 30]),
    (150.0, [232, 40, 40]),
];

/// PROTOTYPE (#610). Draws the knockout meters, the knockouts, the
/// abilities and their tells for the player's tank. A tank driven by a dummy
/// draws nothing.
#[component(uuid = "01421efa-8077-4d4a-b80e-6d5942597cd4", hooks(Hud))]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Knockout HUD (prototype)")]
#[serde(default)]
pub struct ComponentPoiseHud {
    /// Distance of the ability panel from the bottom of the screen.
    #[reflect_attr(min = 0.0, speed = 0.5)]
    pub screen_margin: f32,
    /// Show the controls under the ability panel.
    pub show_controls: bool,
}

impl Default for ComponentPoiseHud {
    fn default() -> Self {
        Self {
            screen_margin: 30.0,
            show_controls: true,
        }
    }
}

impl ComponentHud for ComponentPoiseHud {
    fn build_hud(
        this: HookTarget<Self>,
        ctx: ComponentReadContext,
        ui: &mut UiArena,
        viewport: UiRect,
    ) -> Option<UiNodeHandle> {
        let (scene, player) = (ctx.scene, ctx.game_object);
        let hud = &this.read(scene, |hud| *hud)?;
        scene.read_component::<ComponentTankController, _, _>(player, |_| ())?;
        if !super::is_player(scene, player) {
            return None;
        }
        let mut p = Painter::new(viewport);
        let width = viewport.width() / p.scale;
        let height = viewport.height() / p.scale;
        let tanks: Vec<_> = scene.objects_with::<ComponentKnockout>().collect();
        if let Some(projection) = Projection::scene(scene, width, height) {
            paint_zones(&mut p, scene, &projection);
            paint_pickups(&mut p, scene, &projection);
            paint_wells(&mut p, scene, &projection);
            paint_gadgets(&mut p, scene, &projection);
            for &tank in &tanks {
                paint_charge(&mut p, scene, &projection, tank);
            }
            for &tank in &tanks {
                if let Some(abilities) =
                    scene.read_component::<ComponentTankAbilities, _, _>(tank, |a| *a)
                {
                    paint_swing(&mut p, scene, &projection, tank, &abilities);
                    paint_hook_line(&mut p, scene, &projection, &abilities);
                    paint_boot(&mut p, &projection, &abilities);
                }
            }
            for &tank in &tanks {
                paint_tank_meter(&mut p, scene, &projection, tank);
            }
            paint_flashes(&mut p, scene, &projection);
        }
        paint_match(&mut p, scene, player, width, height);
        let abilities =
            scene.read_component::<ComponentTankAbilities, _, _>(player, |abilities| *abilities);
        paint_panel(
            &mut p,
            scene,
            player,
            hud,
            abilities.as_ref(),
            width,
            height,
        );
        Some(finish_hud(ui, p, viewport, &[]))
    }
}

/// The meter's colour at `percent`, from calm to danger.
pub(crate) fn meter_color(percent: f32) -> UiColor {
    let percent = percent.max(0.0);
    let mut color = METER_COLORS[METER_COLORS.len() - 1].1;
    for pair in METER_COLORS.windows(2) {
        let (from, a) = pair[0];
        let (to, b) = pair[1];
        if percent <= to {
            let t = ((percent - from) / (to - from)).clamp(0.0, 1.0);
            let mix = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8;
            color = [mix(0), mix(1), mix(2)];
            break;
        }
    }
    UiColor::rgba(color[0], color[1], color[2], 255)
}

fn lerp_color(a: UiColor, b: UiColor, t: f32) -> UiColor {
    let t = t.clamp(0.0, 1.0);
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    UiColor::rgba(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b), mix(a.a, b.a))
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
        p.line(a, b, BLACK, 7.0);
        p.line(a, b, ROPE, 3.0);
        p.circle(b.0, b.1, 8.0, BLACK);
        p.circle(b.0, b.1, 5.0, ROPE);
        return;
    };
    let core = lerp_color(RED, AMBER, left);
    let width = 3.0 + 2.5 * left;
    if left > 0.3 {
        p.line(a, b, BLACK, width + 5.0);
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
            p.line(a, mid, BLACK, 4.0);
            p.line(mid, b, BLACK, 4.0);
            p.line(a, mid, core, 2.0);
            p.line(mid, b, core, 2.0);
        }
    }
    p.circle(b.0, b.1, 9.0, BLACK);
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
        p.line(pair[0], pair[1], BLACK, 7.0);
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
    p.polygon(&grow(&sole, 3.0), BLACK);
    p.polygon(&sole, SOLE);
    p.polygon(&grow(&sole, -3.0), LEATHER);
    p.polygon(&grow(&shaft, 3.0), BLACK);
    p.polygon(&shaft, LEATHER);
}

/// A label with a pop, scaled up for its first moments.
#[allow(clippy::too_many_arguments)]
fn pop_label(p: &mut Painter, x: f32, y: f32, text: &str, size: f32, color: UiColor, age: f32) {
    let fade = ((0.9 - age) / 0.3).clamp(0.0, 1.0);
    let pop = 1.0 + 0.5 * (1.0 - age / 0.15).clamp(0.0, 1.0);
    p.label(
        x,
        y - age * 30.0,
        text,
        size,
        color.with_alpha(fade),
        TextAnchor::Center,
        None,
        true,
        Some(4.0),
    );
    if let Some(PaintCommand::Label(label)) = p.commands.last_mut() {
        label.scale = pop;
    }
}

/// The meter over `tank`: its percentage, coloured by danger, and its
/// state; an anchor's ring round it.
fn paint_tank_meter(p: &mut Painter, scene: &Scene, projection: &Projection, tank: GameObject) {
    let Some(knockout) = scene.read_component::<ComponentKnockout, _, _>(tank, Clone::clone) else {
        return;
    };
    let state = knockout.state();
    let position = scene.world_transform(tank).position;
    if state.is_knocked_out() {
        // A moment where it went, then nothing until it is back.
        let recent = matches!(state.stance, Stance::KnockedOut { elapsed } if elapsed < 1.5);
        if let Some((x, y)) = projection.point(position).filter(|_| recent) {
            p.label(
                x,
                y,
                "KO!",
                40.0,
                RED,
                TextAnchor::Center,
                None,
                true,
                Some(4.0),
            );
        }
        return;
    }
    if state.is_anchored() {
        let points: Vec<_> = (0..=24)
            .filter_map(|i| {
                let angle = i as f32 / 24.0 * std::f32::consts::TAU;
                projection.point(position + vec3(angle.cos(), 0.15, angle.sin()) * ANCHOR_RADIUS)
            })
            .collect();
        for pair in points.windows(2) {
            p.line(pair[0], pair[1], BLACK, 8.0);
        }
        for pair in points.windows(2) {
            p.line(pair[0], pair[1], ANCHOR, 4.0);
        }
    }
    let Some(bounds) = projection.visual_bounds(scene, tank) else {
        return;
    };
    let x = (bounds.left + bounds.right) * 0.5;
    let y = bounds.top - 14.0;
    p.fill(x - 40.0, y - 15.0, 80.0, 30.0, BLACK.with_alpha(0.75), 8.0);
    p.fill(
        x - 40.0,
        y + 11.0,
        80.0,
        4.0,
        team_color(team_of(scene, tank)),
        2.0,
    );
    p.label(
        x,
        y - 1.0,
        format!("{:.0}%", state.percent),
        24.0,
        meter_color(state.percent),
        TextAnchor::Center,
        None,
        true,
        Some(3.0),
    );
    let tag = match state.stance {
        Stance::KnockedDown { .. } => Some(("DOWN", AMBER)),
        Stance::Righting { .. } => Some(("RECOVERING", AMBER)),
        Stance::Hooked => Some(("HOOKED", AMBER)),
        _ if state.is_invulnerable() => Some(("RESPAWNED", LIGHT)),
        _ if state.is_anchored() => Some(("ANCHORED", ANCHOR)),
        _ if state.is_immune() => Some(("IMMUNE", LIGHT)),
        _ => None,
    };
    if let Some((text, color)) = tag {
        p.label(
            x,
            y - 28.0,
            text,
            16.0,
            color,
            TextAnchor::Center,
            None,
            true,
            Some(3.0),
        );
    }
    let since_perfect = scene
        .read_component::<ComponentTankAbilities, _, _>(tank, |a| a.since_perfect)
        .unwrap_or(f32::INFINITY);
    // The newest callout only.
    let callouts = [
        ("PERFECT!", CYAN, since_perfect, 52.0),
        ("SLAM!", LIGHT, knockout.since_slam, 32.0),
        ("LAUNCH!", AMBER, knockout.since_launch, 32.0),
    ];
    if let Some((text, color, age, size)) = callouts
        .into_iter()
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .filter(|callout| callout.2 < 0.9)
    {
        pop_label(p, x, y - 52.0, text, size, color, age);
    }
}

fn team_color(team: Option<u32>) -> UiColor {
    match team {
        Some(team) if team == TEAMS[0] => CYAN,
        Some(team) if team == TEAMS[1] => RED,
        _ => MUTED,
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
    let steps = ((40.0 * share).ceil() as usize).max(1);
    let points: Vec<_> = (0..=steps)
        .map(|i| {
            let angle = i as f32 / steps as f32 * share * std::f32::consts::TAU;
            projection.point(center + vec3(angle.sin(), 0.0, angle.cos()) * radius)
        })
        .collect();
    for pair in points.windows(2) {
        if let (Some(a), Some(b)) = (pair[0], pair[1]) {
            p.line(a, b, color, width);
        }
    }
}

/// Each zone's ring on the ground in its owner's colour, its letter, and how
/// far it is taken as a second, brighter ring.
fn paint_zones(p: &mut Painter, scene: &Scene, projection: &Projection) {
    for (i, (zone, center)) in zones(scene).into_iter().enumerate() {
        let Some(zone) = scene.read_component::<ComponentCaptureZone, _, _>(zone, |zone| *zone)
        else {
            continue;
        };
        let center = center + Vec3::y() * 0.1;
        let owner = team_color(zone.state.owner);
        ring(p, projection, center, zone.radius, 1.0, BLACK, 8.0);
        ring(p, projection, center, zone.radius, 1.0, owner, 4.0);
        if zone.state.progress > 0.0 {
            let color = team_color(zone.state.taker);
            let inner = zone.radius - 0.5;
            ring(
                p,
                projection,
                center,
                inner,
                zone.state.progress,
                color,
                9.0,
            );
        }
        if let Some((x, y)) = projection.point(center) {
            p.label(
                x,
                y,
                zone_letter(i),
                40.0,
                owner.with_alpha(0.7),
                TextAnchor::Center,
                None,
                true,
                Some(3.0),
            );
        }
    }
}

fn zone_letter(index: usize) -> &'static str {
    ["A", "B", "C", "D", "E"].get(index).copied().unwrap_or("?")
}

/// Each gun lying about by name, or the seconds until it is back in a ring
/// that fills.
fn paint_pickups(p: &mut Painter, scene: &Scene, projection: &Projection) {
    for object in scene.objects_with::<ComponentGunPickup>() {
        let Some(pickup) = scene.read_component::<ComponentGunPickup, _, _>(object, |p| *p) else {
            continue;
        };
        let center = scene.world_transform(object).position + Vec3::y() * 0.1;
        ring(p, projection, center, pickup.radius, 1.0, BLACK, 7.0);
        let there = 1.0 - (pickup.wait / pickup.respawn_time.max(1e-3)).clamp(0.0, 1.0);
        let color = if pickup.wait > 0.0 { MUTED } else { AMBER };
        ring(p, projection, center, pickup.radius, there, color, 4.0);
        let (text, height) = if pickup.wait > 0.0 {
            (format!("{:.0}", pickup.wait.ceil()), 0.0)
        } else {
            (pickup.gun.name().to_string(), 2.2)
        };
        if let Some((x, y)) = projection.point(center + Vec3::y() * height) {
            p.label(
                x,
                y,
                text,
                if pickup.wait > 0.0 { 30.0 } else { 18.0 },
                color,
                TextAnchor::Center,
                None,
                true,
                Some(3.0),
            );
        }
    }
}

/// An open well's rings closing in on it, faster as it runs out.
fn paint_wells(p: &mut Painter, scene: &Scene, projection: &Projection) {
    for object in scene.objects_with::<ComponentGravityWell>() {
        let Some(well) = scene.read_component::<ComponentGravityWell, _, _>(object, |well| *well)
        else {
            continue;
        };
        if !well.is_open() {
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

/// The bounce pads' rings and the way they throw, the tethers, and each
/// sticky bomb's fuse.
fn paint_gadgets(p: &mut Painter, scene: &Scene, projection: &Projection) {
    for object in scene.objects_with::<ComponentBouncePad>() {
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
        if let Some((a, b)) = ends {
            let (a, b) = (hull_center(scene, a), hull_center(scene, b));
            world_line(p, projection, a, b, BLACK, 9.0);
            world_line(p, projection, a, b, WELL, 5.0);
        }
    }
    for object in scene.objects_with::<ComponentStickyBomb>() {
        let Some(fuse) = scene.read_component::<ComponentStickyBomb, _, _>(object, |b| b.fuse)
        else {
            continue;
        };
        let at = scene.world_transform(object).position + Vec3::y() * 0.8;
        if let Some((x, y)) = projection.point(at) {
            // It blinks faster as it runs out.
            let red = (fuse * if fuse < 1.0 { 8.0 } else { 3.0 }).fract() < 0.5;
            let color = if red { RED } else { LIGHT };
            let text = format!("{:.0}", fuse.max(0.0).ceil());
            let anchor = TextAnchor::Center;
            p.label(x, y, text, 34.0, color, anchor, None, true, Some(3.0));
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
fn paint_flashes(p: &mut Painter, scene: &Scene, projection: &Projection) {
    for object in scene.objects_with::<ComponentFlash>() {
        let Some(flash) = scene.read_component::<ComponentFlash, _, _>(object, |flash| *flash)
        else {
            continue;
        };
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
                    CYAN.with_alpha(fade * 0.6),
                    width + 8.0,
                );
                world_line(p, projection, from, to, LIGHT.with_alpha(fade), width);
            }
            FlashKind::Perfect => {
                let radius = flash.radius * (0.4 + 0.9 * t);
                for i in 0..8 {
                    let angle = i as f32 / 8.0 * std::f32::consts::TAU;
                    let ray = vec3(angle.sin(), 0.0, angle.cos());
                    let from = flash.from + ray * radius * 0.45;
                    let to = flash.from + ray * radius * if i % 2 == 0 { 1.5 } else { 1.0 };
                    world_line(p, projection, from, to, LIGHT.with_alpha(fade), 9.0 * fade);
                }
                ring(
                    p,
                    projection,
                    flash.from,
                    radius,
                    1.0,
                    CYAN.with_alpha(fade),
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
                    LIGHT.with_alpha(fade * 0.7),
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
                LIGHT.with_alpha(0.55 * (1.0 - back)),
                16.0 * (1.0 - back) + 2.0,
            );
        }
    }
}

/// The match at the top of the screen: both scores filling towards the
/// middle, the zones between them, and the winner once there is one. A
/// scene without a match counts knockouts instead.
fn paint_match(p: &mut Painter, scene: &Scene, player: GameObject, width: f32, height: f32) {
    let game = scene
        .objects_with::<ComponentDomination>()
        .find_map(|object| {
            scene.read_component::<ComponentDomination, _, _>(object, |game| {
                (game.score, game.target_score)
            })
        });
    let middle = width * 0.5;
    let Some((score, target)) = game else {
        let knockouts = |own: bool| -> u32 {
            scene
                .objects_with::<ComponentKnockout>()
                .filter(|&tank| (tank == player) == own)
                .filter_map(|tank| {
                    scene.read_component::<ComponentKnockout, _, _>(tank, |k| k.state.knockouts)
                })
                .sum()
        };
        p.panel(middle - 210.0, 18.0, 420.0, 46.0, 8.0);
        let text = format!(
            "KNOCKED OUT    YOU {}    ENEMY {}",
            knockouts(true),
            knockouts(false)
        );
        p.label(
            middle,
            41.0,
            text,
            20.0,
            LIGHT,
            TextAnchor::Center,
            None,
            true,
            None,
        );
        return;
    };
    let zones = zones(scene);
    let slot = 50.0;
    let zones_w = slot * zones.len() as f32;
    let bar = 230.0;
    p.panel(
        middle - zones_w * 0.5 - bar - 28.0,
        16.0,
        zones_w + bar * 2.0 + 56.0,
        62.0,
        10.0,
    );
    for (side, team) in [(-1.0, 0), (1.0, 1)] {
        let color = team_color(Some(TEAMS[team]));
        let share = (score.points[team] / target.max(1.0)).clamp(0.0, 1.0);
        let inner = middle + side * (zones_w * 0.5 + 10.0);
        let left = |w: f32| if side < 0.0 { inner - w } else { inner };
        p.fill(left(bar), 28.0, bar, 38.0, BLACK, 6.0);
        p.fill(left(bar * share), 28.0, bar * share, 38.0, color, 6.0);
        p.label(
            inner + side * bar * 0.5,
            47.0,
            format!("{:.0} / {target:.0}", score.points[team].floor()),
            22.0,
            LIGHT,
            TextAnchor::Center,
            None,
            true,
            Some(3.0),
        );
    }
    for (i, (zone, _)) in zones.iter().enumerate() {
        let Some(state) =
            scene.read_component::<ComponentCaptureZone, _, _>(*zone, |zone| zone.state)
        else {
            continue;
        };
        let x = middle + (i as f32 - (zones.len() - 1) as f32 * 0.5) * slot;
        p.circle(x, 47.0, 21.0, BLACK);
        if state.progress > 0.0 {
            p.circle(
                x,
                47.0,
                21.0 * state.progress.sqrt(),
                team_color(state.taker),
            );
        }
        p.circle(x, 47.0, 15.0, team_color(state.owner));
        p.label(
            x,
            47.0,
            zone_letter(i),
            20.0,
            if state.contested { AMBER } else { LIGHT },
            TextAnchor::Center,
            None,
            true,
            Some(3.0),
        );
    }
    paint_winner(p, scene, player, &score, width, height);
}

fn paint_winner(
    p: &mut Painter,
    scene: &Scene,
    player: GameObject,
    score: &Score,
    width: f32,
    height: f32,
) {
    let Some(winner) = score.winner else {
        return;
    };
    let y = height * 0.36;
    p.fill(0.0, y - 70.0, width, 140.0, BLACK.with_alpha(0.8), 0.0);
    let (text, color) = if winner == TEAMS[0] {
        ("BLUE WINS", CYAN)
    } else {
        ("RED WINS", RED)
    };
    let own = team_of(scene, player) == Some(winner);
    let under = format!(
        "{}  ·  {:.0} : {:.0}  ·  BACKSPACE FOR A REMATCH",
        if own { "VICTORY" } else { "DEFEAT" },
        score.points[0].floor(),
        score.points[1].floor(),
    );
    for (text, y, size, color) in [
        (text.to_string(), y - 16.0, 72.0, color),
        (under, y + 42.0, 20.0, LIGHT),
    ] {
        p.label(
            width * 0.5,
            y,
            text,
            size,
            color,
            TextAnchor::Center,
            None,
            true,
            Some(4.0),
        );
    }
}

/// The player's guns by their number keys: what is loaded, or how far the
/// reload is.
fn paint_guns(p: &mut Painter, scene: &Scene, player: GameObject, x: f32, y: f32, w: f32) {
    let Some(guns) = scene.read_component::<ComponentTankGuns, _, _>(player, |guns| *guns) else {
        return;
    };
    let slot = (w - 3.0 * 10.0) / 4.0;
    for (i, gun) in Gun::ALL.into_iter().enumerate() {
        let x = x + i as f32 * (slot + 10.0);
        let load = guns.load(gun);
        let tuning = guns.tuning(gun);
        let current = guns.state.current == gun;
        if current {
            p.fill(x - 3.0, y - 3.0, slot + 6.0, 40.0, AMBER, 8.0);
        }
        p.fill(x, y, slot, 34.0, BLACK, 6.0);
        let full = if load.reload > 0.0 {
            1.0 - load.reload / tuning.reload.max(1e-3)
        } else {
            load.ammo as f32 / tuning.magazine.max(1) as f32
        };
        let tint = if load.reload > 0.0 { MUTED } else { AMBER };
        p.fill(
            x,
            y,
            slot * full.clamp(0.0, 1.0),
            34.0,
            tint.with_alpha(0.35),
            6.0,
        );
        let color = if current { LIGHT } else { MUTED };
        let name = format!("{}  {}", i + 1, gun.name());
        p.label(
            x + 8.0,
            y + 17.0,
            name,
            13.0,
            color,
            TextAnchor::CenterLeft,
            None,
            true,
            None,
        );
        let ammo = if load.reload > 0.0 {
            format!("{:.1}", load.reload)
        } else if !load.is_held() {
            "-".into()
        } else if let Some(total) = load.total {
            // Loaded, and what is left after it.
            format!("{} / {}", load.ammo, total - load.ammo)
        } else {
            load.ammo.to_string()
        };
        p.label(
            x + slot - 8.0,
            y + 17.0,
            ammo,
            16.0,
            color,
            TextAnchor::CenterRight,
            None,
            true,
            None,
        );
    }
}

/// The bottom panel: the player's meter, and its abilities with their keys
/// and cooldowns.
fn paint_panel(
    p: &mut Painter,
    scene: &Scene,
    player: GameObject,
    hud: &ComponentPoiseHud,
    abilities: Option<&ComponentTankAbilities>,
    width: f32,
    height: f32,
) {
    let Some(knockout) = scene.read_component::<ComponentKnockout, _, _>(player, Clone::clone)
    else {
        return;
    };
    let panel_w = (width * 0.4).clamp(520.0, 720.0);
    let panel_h = 214.0;
    let x = (width - panel_w) * 0.5;
    let y = height - hud.screen_margin - panel_h - if hud.show_controls { 22.0 } else { 0.0 };
    p.panel(x, y, panel_w, panel_h, 10.0);

    // The meter.
    let state = knockout.state();
    let inner_x = x + 18.0;
    let inner_w = panel_w - 36.0;
    p.label(
        inner_x,
        y + 34.0,
        format!("{:.0}%", state.percent),
        44.0,
        meter_color(state.percent),
        TextAnchor::CenterLeft,
        None,
        true,
        Some(3.0),
    );
    let word = match state.stance {
        Stance::KnockedDown { .. } => "TUMBLING  ·  SHIFT BOOSTS  ·  X SLAMS  ·  G SWAPS",
        Stance::Righting { .. } => "RECOVERING",
        Stance::Hooked => "HOOKED",
        Stance::KnockedOut { .. } => "KNOCKED OUT  ·  BACK SOON",
        Stance::Upright if state.is_invulnerable() => "RESPAWNED  ·  INVULNERABLE",
        Stance::Upright if state.is_anchored() => "ANCHORED",
        Stance::Upright => "KNOCKOUT METER",
    };
    p.label(
        inner_x + inner_w,
        y + 34.0,
        word,
        16.0,
        LIGHT,
        TextAnchor::CenterRight,
        None,
        true,
        None,
    );

    paint_guns(p, scene, player, inner_x, y + 62.0, inner_w);

    // The abilities, three to a row.
    let Some(a) = abilities else {
        return;
    };
    let quick = drive::quick(scene, player).is_some();
    let dodges = a.dodges_left(drive::dodges(scene, player));
    // Until the next dodge is back.
    let next_dodge = if dodges > 0 || a.dodge_cooldown <= 0.0 {
        0.0
    } else {
        a.dodge_cooldown_remaining - a.dodge_cooldown * (drive::dodges(scene, player) - 1) as f32
    };
    let mut slots = vec![
        (
            "E",
            "BOOT",
            a.boot_cooldown_remaining,
            a.boot_cooldown,
            a.since_kick < 0.2,
        ),
        (
            "Q",
            "HOOK",
            a.hook_cooldown_remaining,
            a.hook_cooldown,
            a.hook_swing().is_some(),
        ),
        (
            "SHIFT",
            match (state.is_upright(), quick, dodges) {
                (true, true, 2..) => "DODGE  X2",
                (true, true, 1) => "DODGE  X1",
                (true, ..) => "DODGE",
                (false, ..) => "BOOST",
            },
            if state.is_upright() {
                next_dodge
            } else if quick {
                a.boost_cooldown_remaining.max(next_dodge)
            } else {
                a.boost_cooldown_remaining
            },
            if state.is_upright() {
                a.dodge_cooldown
            } else {
                a.boost_cooldown
            },
            a.dodge_elapsed.is_some(),
        ),
        (
            "CTRL",
            "ANCHOR",
            a.anchor_cooldown_remaining,
            a.anchor_cooldown,
            state.is_anchored(),
        ),
        (
            "R",
            "MINE",
            a.mine_cooldown_remaining,
            a.mine_cooldown,
            false,
        ),
        (
            "F",
            "WELL",
            a.well_cooldown_remaining,
            a.well_cooldown,
            false,
        ),
    ];
    if let Some(g) = scene.read_component::<ComponentTankGadgets, _, _>(player, |g| *g) {
        slots.extend(Gadget::ALL.map(|gadget| {
            let (key, name) = gadget.label();
            let active = gadget == Gadget::Slam && g.slam.is_some();
            (key, name, g.wait(gadget), g.cooldown(gadget), active)
        }));
    }
    let slot_w = (inner_w - 3.0 * 10.0) / 4.0;
    for (i, (key, name, remaining, cooldown, active)) in slots.into_iter().enumerate() {
        let sx = inner_x + (i % 4) as f32 * (slot_w + 10.0);
        let sy = y + 104.0 + (i / 4) as f32 * 36.0;
        let ready = remaining <= 0.0;
        p.fill(sx, sy, slot_w, 30.0, BLACK, 6.0);
        let charged = if ready || cooldown <= 0.0 {
            1.0
        } else {
            1.0 - (remaining / cooldown).clamp(0.0, 1.0)
        };
        let tint = if active {
            AMBER
        } else if ready {
            AMBER.with_alpha(0.35)
        } else {
            MUTED.with_alpha(0.35)
        };
        p.fill(sx, sy, slot_w * charged, 30.0, tint, 6.0);
        let key_w = 14.0 + 9.0 * key.len() as f32;
        p.fill(sx + 3.0, sy + 3.0, key_w, 24.0, LIGHT, 4.0);
        p.label(
            sx + 3.0 + key_w * 0.5,
            sy + 15.0,
            key,
            14.0,
            BLACK,
            TextAnchor::Center,
            None,
            false,
            None,
        );
        p.label(
            sx + key_w + 10.0,
            sy + 15.0,
            name,
            15.0,
            if ready { LIGHT } else { MUTED },
            TextAnchor::CenterLeft,
            None,
            true,
            None,
        );
        if !ready {
            p.label(
                sx + slot_w - 8.0,
                sy + 15.0,
                format!("{remaining:.1}"),
                14.0,
                LIGHT,
                TextAnchor::CenterRight,
                None,
                false,
                None,
            );
        }
    }
    if hud.show_controls {
        p.label(
            width * 0.5,
            y + panel_h + 14.0,
            if quick {
                "T: NEW DRIVING  ·  WASD drive  ·  LMB shoot  ·  1-4 guns  ·  SHIFT dodges, or boosts back while you tumble  ·  hold Q or RMB to hook, swing with the turret  ·  BACKSPACE resets"
            } else {
                "T: OLD DRIVING  ·  WASD drive  ·  LMB shoot  ·  1-4 guns  ·  SHIFT dodges, or boosts back while you tumble  ·  hold Q or RMB to hook, swing with the turret  ·  BACKSPACE resets"
            },
            14.0,
            LIGHT,
            TextAnchor::Center,
            None,
            false,
            Some(3.0),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::meter_color;

    #[test]
    fn the_meter_turns_from_calm_to_danger() {
        let calm = meter_color(0.0);
        let danger = meter_color(200.0);
        assert_eq!((calm.r, calm.g, calm.b), (235, 242, 247));
        assert_eq!((danger.r, danger.g, danger.b), (232, 40, 40));
        // Greener and bluer the lower the meter.
        assert!(meter_color(30.0).b > meter_color(120.0).b);
        assert!(meter_color(60.0).g > meter_color(140.0).g);
    }
}
