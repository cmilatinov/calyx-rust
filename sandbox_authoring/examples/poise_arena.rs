//! PROTOTYPE (#610): authors `assets/game/scenes/poise_arena.cxscene`, the
//! knockout prototype's domination match on the arena. Run from the
//! repository root: `cargo run -p sandbox_authoring --example poise_arena`.
//!
//! It starts from the arena scene and leaves the arena as it is. The border
//! wall goes, but its outline stays, as the coast: past it lies the sea,
//! level with the creek, so a tank can be knocked into water from anywhere.
//! What stood outside the wall goes too. Each of the three pieces of land
//! the creek leaves holds one capture zone.
#![recursion_limit = "256"]

mod poise_author;

use std::collections::BTreeSet;
use std::fmt::Write;

use calyx_authoring::{TYPE_MESH, TYPE_TEXTURE};
use calyx_engine::assets::AssetRef;
use calyx_engine::component::{
    ColliderShape, ComponentCollider, ComponentMesh, ComponentRigidBody, ComponentTransform,
    RigidBodyType,
};
use calyx_engine::scene::GameObject;
use calyx_engine::terrain::ComponentTerrain;
use calyx_engine::utils::Uuid;
use calyx_engine::water::{ComponentWater, WaterObstacle, WaterPoint, WaterSection};
use image::{ImageBuffer, Luma};
use nalgebra_glm::{vec2, vec3, Vec2, Vec3};
use poise_author::{asset_id, stable, write_meta, Author, PLAYER_PREFAB};
use sandbox::arena::ComponentArena;
use sandbox::drive_surface::ComponentDriveSurface;
use sandbox::poise::domination::{ComponentCaptureZone, ComponentDomination};
use sandbox::poise::guns::Gun;
use sandbox::poise::pickups::ComponentGunPickup;
use sandbox::poise::{ComponentDummyDriver, ComponentKnockout};
use sandbox::tank_camera::ComponentTankCamera;
use sandbox::vision::fog_of_war::ComponentFogOfWar;

/// The water's surface, the creek's and the sea's, in metres.
const WATER_Y: f32 = -0.6;
/// The sea lies this much under the creek, so the two never fight.
const SEA_DROP: f32 = 0.03;
/// Metres the sea reaches from the arena's middle.
const SEA_REACH: f32 = 220.0;
/// The coast's bank: its lip's width on the land, and how far its earth
/// wall leans out and down.
const LIP: f32 = 0.5;
const LEAN: f32 = 0.35;
const FOOT_Y: f32 = -1.25;
/// The foam's width along the coast, in metres.
const FOAM: f32 = 0.5;
/// How wide the rows of the ground's collider are, in metres.
const GROUND_ROW: f32 = 0.25;

/// Everything below is in the Arena's frame, as the arena's generator
/// writes it. The zones: the farm in the south-west, the orchard in the
/// north-west and the field in the east.
const ZONES: [(f32, f32); 3] = [(-27.5, -30.5), (32.5, 2.5), (-25.5, 30.0)];
/// Where each team starts and which way it faces, in degrees.
const BLUE: ([(f32, f32); 3], f32) = ([(0.0, -20.5), (-2.2, -25.0), (2.4, -25.0)], 0.0);
const RED: ([(f32, f32); 3], f32) = ([(-10.0, 17.0), (-12.4, 21.8), (-7.6, 21.8)], 180.0);
/// The guns to pick up, by the far ends of the bridges to the east.
const PICKUPS: [(&str, Gun, u32, f32, f32); 2] = [
    ("Rail Gun", Gun::RailGun, 4, 8.5, 28.5),
    ("Rocket Launcher", Gun::RocketLauncher, 3, 19.0, -12.5),
];

/// The land: the border's outline and the creek that cuts it.
struct Land {
    outline: Vec<Vec2>,
    creek: Vec<Vec<WaterSection>>,
}

impl Land {
    /// How far `p` lies outside the outline: negative inside.
    fn beyond_coast(&self, p: Vec2) -> f32 {
        let ring = &self.outline;
        let mut inside = false;
        let mut nearest = f32::MAX;
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                inside = !inside;
            }
            let ab = b - a;
            let f = ((p - a).dot(&ab) / ab.norm_squared()).clamp(0.0, 1.0);
            nearest = nearest.min((p - (a + ab * f)).norm());
        }
        if inside {
            -nearest
        } else {
            nearest
        }
    }

    /// How far `p` lies beyond the creek's shore: negative over the creek.
    fn beyond_creek(&self, p: Vec2) -> f32 {
        let mut beyond = f32::MAX;
        for pair in self.creek.iter().flat_map(|sections| sections.windows(2)) {
            let (a, b) = (pair[0].center, pair[1].center);
            let ab = b - a;
            let f = ((p - a).dot(&ab) / ab.norm_squared()).clamp(0.0, 1.0);
            let half = pair[0].half_width + (pair[1].half_width - pair[0].half_width) * f;
            beyond = beyond.min((p - (a + ab * f)).norm() - half);
        }
        beyond
    }

    /// Whether `p` is dry.
    fn dry(&self, p: Vec2) -> bool {
        self.beyond_coast(p) < 0.0 && self.beyond_creek(p) > 0.1
    }

    /// The outline moved `out` metres outwards, its corners mitred.
    fn ring(&self, out: f32) -> Vec<Vec2> {
        let ring = &self.outline;
        let n = ring.len();
        // Positive when the outline turns counterclockwise in (x, z).
        let area: f32 = (0..n)
            .map(|i| ring[i].x * ring[(i + 1) % n].y - ring[(i + 1) % n].x * ring[i].y)
            .sum();
        let normal = |i: usize| {
            let along = (ring[(i + 1) % n] - ring[i]).normalize();
            vec2(along.y, -along.x) * area.signum()
        };
        (0..n)
            .map(|i| {
                let (a, b) = (normal((i + n - 1) % n), normal(i));
                ring[i] + (a + b) * (out / (1.0 + a.dot(&b)).max(0.4))
            })
            .collect()
    }
}

/// Rounds each corner of the closed `ring` a little, twice.
fn soften(ring: &[Vec2]) -> Vec<Vec2> {
    let cut = |ring: &[Vec2]| -> Vec<Vec2> {
        (0..ring.len())
            .flat_map(|i| {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                // No more than a metre off each corner.
                let share = (1.0 / (b - a).norm()).min(0.25);
                [a + (b - a) * share, b + (a - b) * share]
            })
            .collect()
    };
    cut(&cut(ring))
}

/// Writes quads, each four corners round a face with one normal, as an OBJ
/// mesh asset, and returns its id.
fn write_mesh(author: &Author, name: &str, quads: &[([Vec3; 4], Vec3)]) -> Uuid {
    let mut obj =
        String::from("# Generated by poise_arena from the arena's outline; do not edit\n");
    for (corners, normal) in quads {
        for corner in corners {
            writeln!(obj, "v {:.4} {:.4} {:.4}", corner.x, corner.y, corner.z).unwrap();
        }
        writeln!(obj, "vn {:.4} {:.4} {:.4}", normal.x, normal.y, normal.z).unwrap();
    }
    for (i, (corners, normal)) in quads.iter().enumerate() {
        let [a, b, c, d] = [1, 2, 3, 4].map(|k| i * 4 + k);
        let face = (corners[1] - corners[0]).cross(&(corners[2] - corners[0]));
        let order = if face.dot(normal) > 0.0 {
            [[a, b, c], [a, c, d]]
        } else {
            [[a, c, b], [a, d, c]]
        };
        for triangle in order {
            let corners = triangle.map(|v| format!("{v}//{}", i + 1));
            writeln!(obj, "f {}", corners.join(" ")).unwrap();
        }
    }
    let path = author.assets.join(format!("{name}.obj"));
    std::fs::write(&path, obj).unwrap();
    let id = stable(name);
    write_meta(&path.with_extension("meta"), id, name, TYPE_MESH);
    id
}

fn find(author: &Author, name: &str) -> GameObject {
    author
        .scene
        .objects()
        .find(|&object| author.scene.name(object) == name)
        .unwrap_or_else(|| panic!("no {name}"))
}

/// The strips between neighbouring rings of the coast, for as far as the
/// coast is land: broken where the creek runs out.
fn coast(land: &Land, rings: &[(f32, f32)]) -> Vec<([Vec3; 4], Vec3)> {
    let lines: Vec<_> = rings.iter().map(|&(out, y)| (land.ring(out), y)).collect();
    let n = land.outline.len();
    let mut quads = Vec::new();
    for i in 0..n {
        let next = (i + 1) % n;
        let steps = ((land.outline[next] - land.outline[i]).norm() / 0.4)
            .ceil()
            .max(1.0) as usize;
        for step in 0..steps {
            let at = |line: &(Vec<Vec2>, f32), k: usize| {
                let p = line.0[i].lerp(&line.0[next], k as f32 / steps as f32);
                vec3(p.x, line.1, p.y)
            };
            let middle =
                land.outline[i].lerp(&land.outline[next], (step as f32 + 0.5) / steps as f32);
            if land.beyond_creek(middle) < 0.1 {
                continue;
            }
            for pair in lines.windows(2) {
                let corners = [
                    at(&pair[0], step),
                    at(&pair[0], step + 1),
                    at(&pair[1], step + 1),
                    at(&pair[1], step),
                ];
                let face = (corners[1] - corners[0]).cross(&(corners[3] - corners[0]));
                if face.norm() < 1e-5 {
                    continue;
                }
                // Every face of the coast looks up, or out where it is steep.
                let normal = face.normalize();
                let normal = if normal.y < 0.0 { -normal } else { normal };
                quads.push((corners, normal));
            }
        }
    }
    quads
}

fn main() {
    let mut author = Author::with_arena();
    let assets = author.assets.clone();
    let material =
        |name: &str| -> Uuid { asset_id(&assets, &format!("generated/materials/sunny/{name}")) };
    let arena = find(&author, "Arena");
    let base = author.scene.transform(arena).position;

    // The coast runs along the wall's outer face.
    let outline = author
        .scene
        .read_component::<ComponentArena, _, _>(arena, |arena| arena.border_outer.clone())
        .unwrap();
    let creeks = ["Arena Creek", "Arena Creek South Branch"].map(|name| find(&author, name));
    let creek = creeks
        .map(|object| {
            author
                .scene
                .read_component::<ComponentWater, _, _>(object, |water| {
                    water.path().sections().expect("the creek meshes")
                })
                .unwrap()
        })
        .to_vec();
    let land = Land {
        outline: soften(&outline),
        creek,
    };

    // Out: the normal match's actors, the border, the creek's blockers and
    // whatever stands outside.
    let kept = ["Arena", "Sky", "Sun", "Post Process"];
    let roots: Vec<_> = author
        .scene
        .objects()
        .filter(|&object| author.scene.parent(object) == author.scene.parent(arena))
        .collect();
    for object in roots {
        if !kept.contains(&author.scene.name(object).as_str()) {
            author.scene.delete(object);
        }
    }
    let mut removed = BTreeSet::new();
    let pieces: Vec<_> = author.scene.children(arena).collect();
    for object in pieces {
        let name = author.scene.name(object).to_string();
        let at = author.scene.transform(object).position;
        let gone = [
            "Arena Wall Border",
            "Arena Cover Border",
            "Arena Creek Blocker",
        ]
        .iter()
        .any(|prefix| name.starts_with(prefix))
            || name == "Arena Floor"
            || land.beyond_coast(vec2(at.x, at.z)) > -0.3;
        if gone {
            author.scene.delete(object);
            removed.insert(name);
        }
    }
    author.scene.flush_deletes();
    println!("Removed {} pieces of the arena", removed.len());
    let post = find(&author, "Post Process");
    author.scene.remove_component::<ComponentFogOfWar>(post);

    // The ground tanks drive and land on, in rows cut at the shores.
    let (mut low, mut high) = (vec2(f32::MAX, f32::MAX), vec2(f32::MIN, f32::MIN));
    for p in &land.outline {
        low = low.inf(p);
        high = high.sup(p);
    }
    let mut quads = Vec::new();
    let rows = ((high.y - low.y) / GROUND_ROW).ceil() as usize;
    let columns = ((high.x - low.x) / GROUND_ROW).ceil() as usize;
    for row in 0..rows {
        let z0 = low.y + row as f32 * GROUND_ROW;
        let mut from: Option<f32> = None;
        for column in 0..=columns {
            let x = low.x + column as f32 * GROUND_ROW;
            let dry = land.dry(vec2(x + GROUND_ROW * 0.5, z0 + GROUND_ROW * 0.5));
            match from {
                None if dry => from = Some(x),
                Some(x0) if !dry => {
                    let z1 = z0 + GROUND_ROW;
                    let corner = |x: f32, z: f32| vec3(x, 0.0, z);
                    quads.push((
                        [corner(x0, z0), corner(x, z0), corner(x, z1), corner(x0, z1)],
                        Vec3::y(),
                    ));
                    from = None;
                }
                _ => {}
            }
        }
    }
    let ground = write_mesh(&author, "game/meshes/poise_arena_ground", &quads);
    let floor = author.object("Knockout Ground", Some(arena), Vec3::zeros());
    author.scene.add_component(
        floor,
        ComponentRigidBody {
            ty: RigidBodyType::Fixed,
            gravity_scale: 0.0,
            can_sleep: false,
            ..Default::default()
        },
    );
    author.scene.add_component(
        floor,
        ComponentCollider {
            shape: ColliderShape::TriangleMesh {
                mesh: AssetRef::from_id(ground),
            },
            friction: 0.8,
            ..Default::default()
        },
    );
    author.scene.add_component(floor, ComponentDriveSurface {});

    // Each bridge's deck, now that no floor runs under it, and its rails:
    // too low to stop a launched tank, high enough to drive along.
    for name in ["West", "North", "South"] {
        let bridge = find(&author, &format!("Arena Prop Bridge {name}"));
        let pose = author.scene.transform(bridge);
        let deck = author.solid(
            arena,
            &format!("Bridge Deck {name}"),
            Vec3::zeros(),
            vec3(4.4, 0.4, 9.4),
        );
        author
            .scene
            .write_component::<ComponentTransform, _>(deck, |transform| {
                transform.transform.position = pose.position - Vec3::y() * 0.2;
                transform.transform.rotation = pose.rotation;
            });
        author.scene.add_component(deck, ComponentDriveSurface {});
        for i in 0..2 {
            let rail = find(&author, &format!("Arena Bridge Rail {name} {i}"));
            author
                .scene
                .write_component::<ComponentCollider, _>(rail, |collider| {
                    if let ColliderShape::Cuboid { half_extents } = &mut collider.shape {
                        half_extents.y = 0.2;
                    }
                });
            author
                .scene
                .write_component::<ComponentTransform, _>(rail, |transform| {
                    transform.transform.position.y = 0.15;
                });
        }
    }

    // The drawn ground: carved under the creek as in the arena, and away
    // past the coast.
    const SAMPLES: u32 = 801;
    let size = author
        .scene
        .read_component::<ComponentTerrain, _, _>(find(&author, "Arena Ground"), |t| t.size)
        .unwrap();
    let height = ImageBuffer::<Luma<u16>, _>::from_fn(SAMPLES, SAMPLES, |column, row| {
        // Row 0 is the +Z edge, as the terrain lays its UVs.
        let p = vec2(
            -size.x * 0.5 + column as f32 * size.x / (SAMPLES - 1) as f32,
            size.y * 0.5 - row as f32 * size.y / (SAMPLES - 1) as f32,
        );
        let coast = land.beyond_coast(p);
        // Inside the lip on both shores; the creek's ramp is the arena's.
        let t = if coast > 0.0 {
            0.0
        } else {
            ((land.beyond_creek(p) - 0.15) / 0.4).min((-coast - 0.05) / 0.4)
        };
        Luma([(t.clamp(0.0, 1.0) * f32::from(u16::MAX)).round() as u16])
    });
    let name = "game/meshes/poise_arena_height";
    let path = assets.join(format!("{name}.png"));
    height.save(&path).unwrap();
    write_meta(
        &path.with_extension("meta"),
        stable(name),
        name,
        TYPE_TEXTURE,
    );
    let terrain = find(&author, "Arena Ground");
    author
        .scene
        .write_component::<ComponentTerrain, _>(terrain, |terrain| {
            terrain.heightmap = AssetRef::from_id(stable(name));
        });

    // The creek runs a little way out into the sea, and draws no banks there.
    for (object, sections) in creeks.into_iter().zip(&land.creek) {
        let points: Vec<_> = sections
            .iter()
            .enumerate()
            .filter(|(i, section)| i % 2 == 0 && land.beyond_coast(section.center) < 3.5)
            .map(|(_, section)| WaterPoint {
                position: section.center,
                width: section.half_width * 2.0,
            })
            .collect();
        author
            .scene
            .write_component::<ComponentWater, _>(object, |water| {
                water.points = points;
                for section in sections {
                    for side in [-1.0, 1.0] {
                        let shore = section.center + section.normal * section.half_width * side;
                        if (-0.1..8.0).contains(&land.beyond_coast(shore)) {
                            water.openings.push(WaterObstacle {
                                position: shore,
                                radius: 0.6,
                            });
                        }
                    }
                }
                water
                    .obstacles
                    .retain(|rock| land.beyond_coast(rock.position) < 0.0);
            });
    }
    // The sea: one wide, slow water, level with the creek.
    let sea = author.object("Sea", Some(arena), vec3(0.0, WATER_Y - SEA_DROP, 0.0));
    let mut water = author
        .scene
        .read_component::<ComponentWater, _, _>(creeks[0], Clone::clone)
        .unwrap();
    water.points = [-SEA_REACH, SEA_REACH]
        .map(|x| WaterPoint {
            position: vec2(x, 0.0),
            width: SEA_REACH * 2.0,
        })
        .to_vec();
    water.cell_size = 4.0;
    water.obstacles.clear();
    water.openings.clear();
    author.scene.add_component(sea, water);

    // The coast: a grassy edge's earth bank, as the creek's, and foam.
    for (name, rings, paint, shadows) in [
        (
            "bank",
            &[(-LIP, 0.02), (0.0, 0.02), (LEAN, FOOT_Y)][..],
            "creek_bank",
            true,
        ),
        (
            "foam",
            &[(0.1, WATER_Y + 0.12), (0.15 + FOAM, WATER_Y + 0.12)][..],
            "barn_trim",
            false,
        ),
    ] {
        let quads = coast(&land, rings);
        let mesh = write_mesh(&author, &format!("game/meshes/poise_arena_{name}"), &quads);
        let object = author.object(&format!("Coast {name}"), Some(arena), Vec3::zeros());
        author.scene.add_component(
            object,
            ComponentMesh {
                mesh: AssetRef::from_id(mesh),
                material: AssetRef::from_id(material(paint)),
                cast_shadows: shadows,
            },
        );
    }

    let world = |x: f32, z: f32| base + vec3(x, 0.0, z);
    for (i, (x, z)) in ZONES.into_iter().enumerate() {
        let zone = author.object(&format!("Zone {i}"), None, world(x, z));
        let mut capture = ComponentCaptureZone::default();
        capture.index = i as u32;
        author.scene.add_component(zone, capture);
    }
    for (name, gun, shots, x, z) in PICKUPS {
        let pickup = author.object(&format!("{name} Pickup"), None, world(x, z));
        let mut component = ComponentGunPickup::default();
        component.gun = gun;
        component.shots = shots;
        author.scene.add_component(pickup, component);
        let rail = gun == Gun::RailGun;
        let width = if rail { 0.28 } else { 0.6 };
        let paint = material(if rail { "pickup_blue" } else { "pickup_yellow" });
        let steel = material("metal_caps");
        for (part, center, size, paint) in [
            ("Stand", vec3(0.0, 0.2, 0.0), vec3(1.2, 0.4, 1.2), steel),
            (
                "Barrel",
                vec3(0.0, 0.8, 0.2),
                vec3(width, width, 2.2),
                paint,
            ),
            ("Breech", vec3(0.0, 0.75, -0.6), vec3(0.7, 0.6, 0.7), steel),
        ] {
            author.slab(pickup, &format!("{name} {part}"), center, size, paint);
        }
    }
    let game = author.object("Domination", None, Vec3::zeros());
    author
        .scene
        .add_component(game, ComponentDomination::default());

    // The player and two bots against three bots.
    for (team, (spots, yaw), paint) in [
        (1, BLUE, "game/materials/tanks/sunny/player_1"),
        (2, RED, "game/materials/tanks/sunny/player_2"),
    ] {
        for (i, (x, z)) in spots.into_iter().enumerate() {
            let player = team == 1 && i == 0;
            let name = match (player, team) {
                (true, _) => "Player".to_string(),
                (_, 1) => format!("Blue {i}"),
                _ => format!("Red {}", i + 1),
            };
            let tank = author.instance(PLAYER_PREFAB, &name, None, world(x, z), yaw);
            if player {
                author.enlist(tank, team);
                let camera = author.part(tank, "Camera");
                author
                    .scene
                    .write_component::<ComponentTankCamera, _>(camera, |camera| {
                        camera.zoom = 1.15;
                        camera.max_zoom = 1.4;
                    });
            } else {
                let mut driver = ComponentDummyDriver::default();
                driver.gun = if i == 1 { Gun::MachineGun } else { Gun::Rifle };
                driver.boot_range = 5.0 + 0.7 * i as f32;
                driver.aim_error = 1.6 + 0.3 * i as f32;
                author.crew(tank, team, paint, driver);
            }
            // Touching the water is the end of a tank.
            let body = author.part(tank, "Tank");
            author
                .scene
                .write_component::<ComponentKnockout, _>(body, |knockout| {
                    knockout.kill_height = WATER_Y;
                });
        }
    }
    author.save("game/scenes/poise_arena", "arena/scene");
}
