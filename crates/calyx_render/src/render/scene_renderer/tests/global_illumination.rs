//! What a scene's global illumination volume lights, measured on the lit image
//! of a small room.

use super::sky::{mirror_material, panorama_sky, COARSE};
use super::*;
use crate::assets::material::MaterialBlendMode;
use crate::assets::mesh::BoneInfo;
use crate::component::{
    ComponentGlobalIlluminationVolume, ComponentPointLight, ComponentRigidBody, ComponentTransform,
    RigidBodyType,
};
use crate::render::DrawCollection;

const SIZE: (u32, u32) = (64, 64);
/// More frames than any volume here takes to measure.
const FRAMES: usize = 8;

/// A matte surface of `color`.
fn matte(context: &Registries, name: &str, color: [f32; 3]) -> AssetHandle<Material> {
    surface(context, name, color, [0.0; 3], 0.0)
}

/// A matte surface of `color` that glows with `emission` times `strength`.
fn surface(
    context: &Registries,
    name: &str,
    [r, g, b]: [f32; 3],
    [er, eg, eb]: [f32; 3],
    strength: f32,
) -> AssetHandle<Material> {
    pbr_material_with(
        context,
        name,
        vec![
            (
                "base_color_factor",
                ShaderVariableValue::Color([r, g, b, 1.0]),
            ),
            ("metallic", ShaderVariableValue::Float(0.0)),
            ("roughness", ShaderVariableValue::Float(1.0)),
            (
                "emission_color",
                ShaderVariableValue::Color([er, eg, eb, 1.0]),
            ),
            ("emission_strength", ShaderVariableValue::Float(strength)),
        ],
    )
}

/// A grey room 8 wide and deep and 4 high, with its floor at y = 0 and its
/// middle over the origin, lit by nothing.
struct Room {
    context: Registries,
    builder: SceneBuilder,
    cube: AssetHandle<Mesh>,
    volume: GameObject,
}

impl Room {
    /// The room, whose wall at x = -4 has the material `left`, or the grey of
    /// the others.
    fn new(context: &Registries, left: Option<&AssetHandle<Material>>) -> Self {
        Self::with_window(context, left, false)
    }

    /// [`Self::new`], or with only the lower half of the wall at x = 4.
    fn with_window(
        context: &Registries,
        left: Option<&AssetHandle<Material>>,
        window: bool,
    ) -> Self {
        let cube = context.assets().cube().expect("missing cube mesh");
        let grey = matte(context, "test/room", [0.7; 3]);
        let mut builder = SceneBuilder::new(context.clone());
        let volume = builder.spawn("volume");
        builder.add_component(
            volume,
            ComponentGlobalIlluminationVolume {
                center: vec3(0.0, 2.0, 0.0),
                size: vec3(8.0, 4.0, 8.0),
                probe_spacing: 2.0,
                strength: 1.0,
            },
        );
        let mut room = Self {
            context: context.clone(),
            builder,
            cube,
            volume,
        };
        room.block(&grey, vec3(0.0, -0.1, 0.0), vec3(8.4, 0.2, 8.4));
        room.block(&grey, vec3(0.0, 4.1, 0.0), vec3(8.4, 0.2, 8.4));
        room.block(
            left.unwrap_or(&grey),
            vec3(-4.1, 2.0, 0.0),
            vec3(0.2, 4.0, 8.0),
        );
        let height = if window { 2.0 } else { 4.0 };
        room.block(&grey, vec3(4.1, height * 0.5, 0.0), vec3(0.2, height, 8.0));
        room.block(&grey, vec3(0.0, 2.0, -4.1), vec3(8.4, 4.0, 0.2));
        room.block(&grey, vec3(0.0, 2.0, 4.1), vec3(8.4, 4.0, 0.2));
        room
    }

    fn block(
        &mut self,
        material: &AssetHandle<Material>,
        position: Vec3,
        size: Vec3,
    ) -> GameObject {
        spawn_box(
            &mut self.builder,
            "block",
            &self.cube,
            material,
            position,
            size,
        )
    }

    /// A glowing white panel, 2 by 2, facing +X from `position`.
    fn panel(&mut self, position: Vec3) -> GameObject {
        let glow = surface(&self.context, "test/panel", [0.0; 3], [1.0; 3], 20.0);
        self.block(&glow, position, vec3(0.1, 2.0, 2.0))
    }

    fn finish(self) -> Lit {
        Lit {
            context: self.context,
            sky: None,
            volume: self.volume,
            scene: self.builder.finish(),
        }
    }
}

struct Lit {
    context: Registries,
    /// The sky of every view, if any.
    sky: Option<SceneEnvironment>,
    scene: Scene,
    volume: GameObject,
}

impl Lit {
    /// The radiance of the surface at `point`, seen from `eye`, once the
    /// volume's light is complete.
    fn radiance(&self, eye: Vec3, point: Vec3) -> Vec3 {
        let view = looking_at(eye, point);
        let mut renderer = render_lit(&self.context, &self.scene, &view, 1, SIZE);
        for _ in 1..FRAMES {
            let view = SceneView {
                environment: self.sky.clone(),
                ..SceneView::new(&view.0, &view.1)
            };
            renderer.render_scene_base(&view, &self.scene, None, None);
        }
        hdr_texel(
            &renderer,
            self.context.render_context(),
            (SIZE.0 / 2, SIZE.1 / 2),
        )
    }

    fn switch_volume(&mut self, on: bool) {
        assert!(self
            .scene
            .set_component_enabled::<ComponentGlobalIlluminationVolume>(self.volume, on));
    }
}

fn looking_at(eye: Vec3, point: Vec3) -> (Camera, Transform) {
    let direction = (point - eye).normalize();
    let up = if direction.y.abs() > 0.9 {
        Vec3::z()
    } else {
        Vec3::y()
    };
    (
        Camera::new(1.0, 60f32.to_radians(), 0.05, 100.0).with_clear_color(Color::BLACK),
        Transform::from_components(
            eye,
            UnitQuaternion::face_towards(&direction, &up),
            vec3(1.0, 1.0, 1.0),
        ),
    )
}

const MIDDLE: Vec3 = Vec3::new(0.0, 2.0, 0.0);
/// On the wall at x = 4.
const FAR_WALL: Vec3 = Vec3::new(4.0, 2.0, 0.0);

#[test]
fn a_glowing_panel_lights_the_wall_opposite_until_its_volume_is_switched_off() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let mut room = Room::new(&context, None);
    room.panel(vec3(-3.9, 2.0, 0.0));
    let mut lit = room.finish();

    let wall = lit.radiance(MIDDLE, FAR_WALL);
    // The 4 square metres of radiance 20 that face the wall from 7.85 metres.
    let expected = 0.7 * 20.0 * 4.0 / (std::f32::consts::PI * 7.85 * 7.85);
    assert!(
        (wall.x - expected).abs() < 0.4 * expected,
        "the wall should reflect about {expected}, got {wall:?}"
    );

    lit.scene
        .write_component(
            lit.volume,
            |volume: &mut ComponentGlobalIlluminationVolume| {
                volume.strength = 0.5;
            },
        )
        .expect("the volume exists");
    assert_near(
        lit.radiance(MIDDLE, FAR_WALL),
        wall * 0.5,
        "half the strength",
    );

    lit.switch_volume(false);
    assert_eq!(lit.radiance(MIDDLE, FAR_WALL), Vec3::zeros());
}

#[test]
fn a_red_wall_reddens_the_floor_beside_it() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let floor = |wall: [f32; 3]| {
        let wall = matte(&context, "test/left_wall", wall);
        let mut room = Room::new(&context, Some(&wall));
        // A lamp above the floor's middle, close to the wall.
        let lamp = room.builder.spawn("lamp");
        room.builder.add_component(
            lamp,
            ComponentPointLight {
                radius: 20.0,
                intensity: 20.0,
                ..Default::default()
            },
        );
        room.builder
            .set_transform(lamp, glm::translation(&vec3(-2.0, 2.0, 0.0)));
        let mut lit = room.finish();
        let point = vec3(-3.0, 0.0, 0.0);
        let with = lit.radiance(MIDDLE, point);
        lit.switch_volume(false);
        with - lit.radiance(MIDDLE, point)
    };

    let beside_red = floor([0.8, 0.02, 0.02]);
    let beside_grey = floor([0.3; 3]);
    assert!(
        beside_red.x > 1.2 * beside_red.y,
        "red light should reach the floor, got {beside_red:?}"
    );
    assert!(
        (beside_grey.x - beside_grey.y).abs() < 0.02 * beside_grey.x,
        "a grey wall adds no colour, got {beside_grey:?}"
    );
}

#[test]
fn a_lamp_behind_a_thin_wall_adds_nothing_in_front_of_it() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let wall_light = |divided: bool| {
        let mut room = Room::new(&context, None);
        room.panel(vec3(-3.9, 2.0, 0.0));
        if divided {
            // 0.1 thick, a twentieth of the probe spacing.
            let grey = matte(&context, "test/divider", [0.7; 3]);
            room.block(&grey, vec3(0.3, 2.0, 0.0), vec3(0.1, 4.0, 8.0));
        }
        let lit = room.finish();
        let eye = vec3(2.0, 2.0, 0.0);
        [
            lit.radiance(eye, FAR_WALL),
            lit.radiance(eye, vec3(1.0, 0.0, 0.0)),
            // The dividing wall's own dark side.
            lit.radiance(eye, vec3(0.35, 2.0, 0.0)),
        ]
    };

    let open = wall_light(false);
    let divided = wall_light(true);
    assert!(open[0].x > 0.05, "without the wall it is lit, got {open:?}");
    for (place, light) in ["the far wall", "the floor", "the dividing wall"]
        .iter()
        .zip(divided)
    {
        assert!(
            light.max() < 0.02 * open[0].x,
            "{place} should be dark, got {light:?} where the open room has {open:?}"
        );
    }
}

#[test]
fn a_moving_object_receives_the_light_and_adds_none() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let moves = |builder: &mut SceneBuilder, object| {
        builder.add_component(object, ComponentRigidBody::default());
    };

    // A dark box in the light of a fixed panel.
    let mut room = Room::new(&context, None);
    room.panel(vec3(-3.9, 2.0, 0.0));
    let grey = matte(&context, "test/moving", [0.7; 3]);
    let moving = room.block(&grey, vec3(1.0, 1.0, 0.0), vec3(1.0, 1.0, 1.0));
    moves(&mut room.builder, moving);
    let lit = room.finish();
    let side = lit.radiance(vec3(-1.0, 1.0, 0.0), vec3(0.5, 1.0, 0.0));
    assert!(
        side.x > 0.1,
        "the panel lights the moving box, got {side:?}"
    );

    // A panel that moves, and one below an object that does.
    for below_a_parent in [false, true] {
        let mut room = Room::new(&context, None);
        let panel = room.panel(vec3(-3.9, 2.0, 0.0));
        if below_a_parent {
            let parent = room.builder.spawn("parent");
            moves(&mut room.builder, parent);
            room.builder
                .scene_mut()
                .set_parent(panel, Some(parent))
                .expect("the parent exists");
        } else {
            moves(&mut room.builder, panel);
        }
        let wall = room.finish().radiance(MIDDLE, FAR_WALL);
        assert_eq!(wall, Vec3::zeros(), "below a parent: {below_a_parent}");
    }
}

#[test]
fn a_mesh_with_bones_adds_no_light() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let wall_light = |bones: bool| {
        let mut room = Room::new(&context, None);
        let mut mesh = {
            let cube = room.cube.read();
            Mesh {
                vertices: cube.vertices.clone(),
                normals: cube.normals.clone(),
                indices: cube.indices.clone(),
                ..Mesh::new()
            }
        };
        if bones {
            let bone = BoneInfo {
                index: 0,
                inverse_bind_transform: Mat4::identity(),
            };
            mesh.bones.insert("root".into(), bone);
        }
        room.cube = context
            .assets()
            .create_or_update("test/panel_mesh".into(), mesh)
            .expect("mesh should be created");
        room.panel(vec3(-3.9, 2.0, 0.0));
        room.finish().radiance(MIDDLE, FAR_WALL)
    };
    assert!(wall_light(false).x > 0.05);
    assert_eq!(wall_light(true), Vec3::zeros());
}

#[test]
fn a_mesh_that_shows_only_its_shadow_adds_no_light_after_an_edit() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let mut edited = Edited::new(&context);
    edited.settle();
    let far = edited.wall();
    assert!(far > 0.05, "the panel lights the wall, got {far}");
    let set_shadow_only = |edited: &mut Edited, shadow_only: bool| {
        edited
            .lit
            .scene
            .write_component(edited.panel, |mesh: &mut ComponentMesh| {
                mesh.shadow_only = shadow_only;
            })
            .expect("the panel has a mesh");
        edited.settle();
    };
    set_shadow_only(&mut edited, true);
    assert_eq!(edited.wall(), 0.0);
    set_shadow_only(&mut edited, false);
    assert_eq!(edited.wall(), far);
}

#[test]
fn a_surface_shaded_from_the_sun_outside_the_box_adds_nothing() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let side_light = |roofed: bool| {
        let cube = context.assets().cube().expect("missing cube mesh");
        let grey = matte(&context, "test/outside", [0.7; 3]);
        let mut builder = SceneBuilder::new(context.clone());
        let volume = builder.spawn("volume");
        builder.add_component(
            volume,
            ComponentGlobalIlluminationVolume {
                size: vec3(4.0, 4.0, 4.0),
                ..Default::default()
            },
        );
        spawn_sun(&mut builder, vec3(0.5, -1.0, 0.0));
        let mut block = |position, size| {
            spawn_box(&mut builder, "block", &cube, &grey, position, size);
        };
        block(vec3(0.0, 0.0, 0.0), vec3(0.5, 0.5, 0.5));
        // Ground that starts 10 units from the box, and a roof over it.
        block(vec3(20.0, -2.0, 0.0), vec3(16.0, 0.2, 20.0));
        if roofed {
            block(vec3(18.0, 5.0, 0.0), vec3(26.0, 0.2, 24.0));
        }
        let lit = Lit {
            context: context.clone(),
            sky: None,
            volume,
            scene: builder.finish(),
        };
        lit.radiance(vec3(2.0, 0.0, 0.0), vec3(0.25, 0.0, 0.0))
    };
    let open = side_light(false);
    assert!(
        open.x > 0.005,
        "sunlit ground lights the block, got {open:?}"
    );
    let roofed = side_light(true);
    // The sun still shines on the edge of the roof, which faces the block.
    assert!(
        roofed.x < 0.15 * open.x,
        "ground in shadow should not, got {roofed:?} where sunlit ground gives {open:?}"
    );
}

#[test]
fn every_kind_of_surface_receives_the_light() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let shaded = |name: &str, shader: &str, variables: Vec<(&str, ShaderVariableValue)>| {
        let registry = context.assets();
        let shader = registry.load::<Shader>(shader).expect("the shader loads");
        let material = registry
            .create_or_update(name.into(), Material::from_shader(&context, shader))
            .expect("material should be created");
        for (variable, value) in variables {
            assert!(material.write().set_variable(variable, value), "{variable}");
        }
        material
    };
    let blended = matte(&context, "test/blended", [0.7; 3]);
    assert!(blended.write().set_blend_mode(MaterialBlendMode::Alpha));
    let grey = ShaderVariableValue::Color([0.5, 0.5, 0.5, 1.0]);
    let blocks = [
        ("opaque", matte(&context, "test/opaque", [0.7; 3])),
        ("blended", blended),
        (
            "grass",
            shaded(
                "test/grass",
                "engine/shaders/mesh/grass",
                vec![("base_color_factor", grey.clone())],
            ),
        ),
        (
            "ground",
            shaded(
                "test/ground",
                "engine/shaders/mesh/ground",
                vec![("grass_color", grey)],
            ),
        ),
    ];
    // The top of a block, or water at the same height.
    let point = vec3(1.0, 1.0, 0.0);
    let eye = vec3(0.0, 2.5, 0.0);
    let light_on = |what: &str, build: &dyn Fn(&mut Room)| {
        let mut room = Room::new(&context, None);
        room.panel(vec3(-3.9, 2.0, 0.0));
        build(&mut room);
        let mut lit = room.finish();
        let with = lit.radiance(eye, point);
        lit.switch_volume(false);
        let without = lit.radiance(eye, point);
        assert!(
            with.min() > without.min() + 0.02,
            "{what} should be lit, got {with:?} with the volume and {without:?} without"
        );
    };
    for (what, material) in &blocks {
        light_on(what, &|room| {
            room.block(material, vec3(1.0, 0.5, 0.0), vec3(1.5, 1.0, 1.5));
        });
    }
    light_on("water", &|room| {
        let water = room.builder.spawn("water");
        room.builder.add_component(
            water,
            ComponentWater {
                points: vec![
                    WaterPoint {
                        position: glm::vec2(0.0, -2.0),
                        width: 3.0,
                    },
                    WaterPoint {
                        position: glm::vec2(0.0, 2.0),
                        width: 3.0,
                    },
                ],
                wave_amplitude: 0.0,
                deep_color: Color::from_rgb(200, 200, 200),
                shallow_color: Color::from_rgb(200, 200, 200),
                glint_strength: 0.0,
                ..Default::default()
            },
        );
        room.builder
            .set_transform(water, glm::translation(&vec3(1.0, 1.0, 0.0)));
    });
}

#[test]
fn a_scene_without_a_volume_renders_as_one_whose_volume_is_switched_off() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let image = |change: &dyn Fn(&mut Lit)| {
        let mut room = Room::new(&context, None);
        room.panel(vec3(-3.9, 2.0, 0.0));
        spawn_sun(&mut room.builder, vec3(0.3, -1.0, 0.2));
        let mut lit = room.finish();
        change(&mut lit);
        let view = looking_at(vec3(3.0, 3.0, 3.0), vec3(-2.0, 0.0, -2.0));
        let mut renderer = render_lit(&context, &lit.scene, &view, 1, SIZE);
        for _ in 1..FRAMES {
            renderer.render_scene_base(&SceneView::new(&view.0, &view.1), &lit.scene, None, None);
            renderer.finalize_scene();
        }
        let image = read_scene_texture(&renderer, context.render_context());
        (image, renderer.draws().bounced_light().is_some())
    };
    let (with, measured) = image(&|_| {});
    assert!(measured);
    let (off, measured) = image(&|lit| lit.switch_volume(false));
    assert!(!measured);
    let (without, measured) = image(&|lit| {
        lit.scene
            .remove_component::<ComponentGlobalIlluminationVolume>(lit.volume)
    });
    assert!(!measured);
    assert!(without == off, "the images differ");
    assert!(without != with, "the volume lights the image");
}

/// A sky that is white all around.
fn white_sky(context: &Registries) -> Option<SceneEnvironment> {
    Some(panorama_sky(context, COARSE, |_, _| Vec3::repeat(1.0)))
}

#[test]
fn a_closed_room_gets_no_sky_light_and_one_with_a_window_some() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let floor = |window: bool, point: Vec3| {
        let mut lit = Room::with_window(&context, None, window).finish();
        lit.sky = white_sky(&context);
        let with = lit.radiance(MIDDLE, point);
        lit.switch_volume(false);
        (with, lit.radiance(MIDDLE, point))
    };
    let (closed, open_ground) = floor(false, vec3(2.0, 0.0, 0.0));
    assert!(
        open_ground.min() > 0.5,
        "without the volume the sky lights the room, got {open_ground:?}"
    );
    assert_eq!(closed, Vec3::zeros());

    let (by_the_window, _) = floor(true, vec3(2.0, 0.0, 0.0));
    let (across_the_room, _) = floor(true, vec3(-3.0, 0.0, 0.0));
    assert!(
        by_the_window.x > 0.02 && by_the_window.x < 0.5 * open_ground.x,
        "the window lets in some light, got {by_the_window:?} of {open_ground:?}"
    );
    assert!(
        across_the_room.x < 0.7 * by_the_window.x,
        "and less further from it, got {across_the_room:?} and {by_the_window:?}"
    );
}

#[test]
fn no_sky_light_shows_along_the_edges_of_a_room_that_fills_the_box() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let sky = white_sky(&context);
    // Off the axes, so rounding puts some pixels just outside the box.
    let lit = Room::new(&context, None).finish();
    let (camera, transform) = looking_at(vec3(-2.3, 1.3, -1.7), vec3(4.0, 3.7, 4.0));
    let size = (512, 512);
    let view = (camera.with_clear_color(Color::WHITE), transform);
    let mut renderer = render_lit(&context, &lit.scene, &view, 1, size);
    for _ in 1..FRAMES {
        let view = SceneView {
            environment: sky.clone(),
            ..SceneView::new(&view.0, &view.1)
        };
        renderer.render_scene_base(&view, &lit.scene, None, None);
    }
    renderer.finalize_scene();
    let image = read_scene_texture(&renderer, context.render_context());
    let bright = image
        .chunks(4)
        .filter(|pixel| pixel[..3].iter().any(|channel| *channel > 8))
        .count();
    assert_eq!(bright, 0, "pixels show the sky's light");
}

#[test]
fn a_mirror_reflects_the_sky_in_the_open_and_not_in_a_closed_room() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let mirror = mirror_material(&context);
    let (position, size) = (vec3(0.0, 1.0, 0.0), vec3(1.0, 1.0, 1.0));
    // The top of the mirror, from a side.
    let (eye, point) = (vec3(-1.5, 3.0, 0.0), vec3(0.0, 1.5, 0.0));

    let mut room = Room::new(&context, None);
    room.block(&mirror, position, size);
    let mut lit = room.finish();
    lit.sky = white_sky(&context);
    assert_eq!(lit.radiance(eye, point), Vec3::zeros());

    let cube = context.assets().cube().expect("missing cube mesh");
    let mut builder = SceneBuilder::new(context.clone());
    let volume = builder.spawn("volume");
    builder.add_component(volume, ComponentGlobalIlluminationVolume::default());
    spawn_box(&mut builder, "mirror", &cube, &mirror, position, size);
    let mut lit = Lit {
        context: context.clone(),
        sky: white_sky(&context),
        volume,
        scene: builder.finish(),
    };
    let with = lit.radiance(eye, point);
    lit.switch_volume(false);
    let without = lit.radiance(eye, point);
    assert!(without.min() > 0.5, "got {without:?}");
    assert!(
        with.min() > 0.95 * without.min(),
        "the mirror should keep its sky, got {with:?} instead of {without:?}"
    );
}

#[test]
fn outside_the_box_the_sky_lights_as_before() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let mut lit = Room::new(&context, None).finish();
    lit.sky = white_sky(&context);
    // The outer side of a wall.
    let (eye, point) = (vec3(8.0, 2.0, 0.0), vec3(4.2, 2.0, 0.0));
    let with = lit.radiance(eye, point);
    lit.switch_volume(false);
    assert!(with.min() > 0.5, "the sky lights the wall, got {with:?}");
    assert_eq!(with, lit.radiance(eye, point));
}

/// A room with a panel, its draws as an editor collects them, and a view of
/// the wall opposite the panel.
struct Edited {
    lit: Lit,
    panel: GameObject,
    glow: AssetHandle<Material>,
    draws: DrawCollection,
    renderer: SceneRenderer,
}

impl Edited {
    fn new(context: &Registries) -> Self {
        let mut room = Room::new(context, None);
        let panel = room.panel(vec3(-3.9, 2.0, 0.0));
        let water = room.builder.spawn("water");
        room.builder.add_component(water, ComponentWater::default());
        room.builder
            .set_transform(water, glm::translation(&vec3(0.0, -50.0, 0.0)));
        let lit = room.finish();
        let view = looking_at(MIDDLE, FAR_WALL);
        Self {
            renderer: render_lit(context, &lit.scene, &view, 1, SIZE),
            glow: context
                .assets()
                .load::<Material>("test/panel")
                .expect("the panel's material exists"),
            draws: DrawCollection::new(context).expect("the white texture loads"),
            lit,
            panel,
        }
    }

    /// The light of the wall as the last collection has it.
    fn wall(&mut self) -> f32 {
        let (camera, transform) = looking_at(MIDDLE, FAR_WALL);
        let view = SceneView::new(&camera, &transform);
        self.renderer
            .render_scene_with(&self.draws, &view, &self.lit.scene, None, None);
        hdr_texel(
            &self.renderer,
            self.lit.context.render_context(),
            (SIZE.0 / 2, SIZE.1 / 2),
        )
        .x
    }

    /// Collects until the light is complete, and returns how often.
    fn settle(&mut self) -> usize {
        for count in 1..=FRAMES {
            self.draws.collect_while_editing(&self.lit.scene);
            if !self.draws.measures_light() {
                return count;
            }
        }
        panic!("the light is not complete after {FRAMES} collections");
    }

    fn move_panel(&mut self, x: f32) {
        self.lit
            .scene
            .write_component(self.panel, |transform: &mut ComponentTransform| {
                transform.transform.position.x = x;
            })
            .expect("the panel exists");
    }
}

#[test]
fn the_light_of_an_edited_scene_follows_each_edit_and_shows_the_old_light_until_then() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let mut edited = Edited::new(&context);
    assert_eq!(edited.settle(), 2, "32 probes, 16 in each collection");
    let far = edited.wall();
    // The water's clock runs, and nothing else changes.
    for _ in 0..3 {
        edited.draws.collect_while_editing(&edited.lit.scene);
        assert!(!edited.draws.measures_light());
    }

    // While the panel is dragged, nothing is measured.
    for x in [-3.0, -2.0, -1.0] {
        edited.move_panel(x);
        edited.draws.collect_while_editing(&edited.lit.scene);
        assert!(edited.draws.measures_light());
        assert_eq!(edited.wall(), far);
    }
    edited.draws.collect_while_editing(&edited.lit.scene);
    assert!(edited.draws.measures_light());
    assert_eq!(edited.wall(), far, "half of the new light is measured");
    edited.settle();
    let near = edited.wall();
    assert!(
        near > 1.5 * far,
        "the panel is closer, got {near} and {far}"
    );

    // The emission of the panel, whose material changes in place.
    assert!(edited
        .glow
        .write()
        .set_variable("emission_strength", ShaderVariableValue::Float(10.0)));
    edited.settle();
    let dim = edited.wall();
    assert!((dim - near * 0.5).abs() < 0.02 * near, "got {dim}");

    // A lamp that does not move.
    let lamp = edited.lit.scene.create(None, None);
    edited.lit.scene.add_component(
        lamp,
        ComponentPointLight {
            radius: 20.0,
            intensity: 20.0,
            ..Default::default()
        },
    );
    edited.draws.collect_while_editing(&edited.lit.scene);
    assert!(edited.draws.measures_light(), "the lamp's light bounces");
}

#[test]
fn a_copy_of_the_scene_shows_the_old_light_until_the_new_one_is_ready() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let mut edited = Edited::new(&context);
    edited.settle();
    let far = edited.wall();

    // Undo restores a snapshot, which makes another scene.
    edited.move_panel(-1.0);
    let scene = &mut edited.lit.scene;
    *scene = scene.restore_snapshot(scene.snapshot());
    edited.draws.collect_while_editing(&edited.lit.scene);
    assert!(edited.draws.measures_light());
    assert_eq!(edited.wall(), far);
    edited.settle();
    assert!(edited.wall() > 1.5 * far);
}

#[test]
fn an_object_that_can_move_after_an_edit_adds_no_more_light() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let mut edited = Edited::new(&context);
    let stand = edited.lit.scene.create(None, None);
    edited
        .lit
        .scene
        .set_parent(edited.panel, Some(stand))
        .expect("the panel moves under the stand");
    edited.settle();
    let lit = edited.wall();

    let body = |ty| ComponentRigidBody {
        ty,
        ..Default::default()
    };
    edited
        .lit
        .scene
        .add_component(stand, body(RigidBodyType::Fixed));
    edited.draws.collect_while_editing(&edited.lit.scene);
    assert!(!edited.draws.measures_light());

    edited
        .lit
        .scene
        .add_component(stand, body(RigidBodyType::Dynamic));
    edited.draws.collect_while_editing(&edited.lit.scene);
    assert!(edited.draws.measures_light());
    edited.settle();
    let dark = edited.wall();
    assert!(dark < 0.1 * lit, "got {dark} and {lit}");
}

#[test]
fn the_light_is_measured_again_after_an_asset_loaded() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let mut edited = Edited::new(&context);
    edited.settle();
    // Whatever loads may be a new version of a mesh or texture.
    context
        .assets()
        .create_or_update("test/loaded".into(), Mesh::new())
        .expect("mesh should be created");
    edited.draws.collect_while_editing(&edited.lit.scene);
    assert!(edited.draws.measures_light());
}

#[test]
fn a_running_scene_has_all_of_its_light_at_once_and_keeps_it() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let mut edited = Edited::new(&context);
    edited.draws.collect(&edited.lit.scene);
    assert!(!edited.draws.measures_light());
    let light = edited.wall();
    assert!(light > 0.05, "got {light}");
    edited.move_panel(-1.0);
    for _ in 0..FRAMES {
        edited.draws.collect(&edited.lit.scene);
    }
    assert_eq!(edited.wall(), light);
}

#[test]
fn a_second_volume_is_not_used_and_warns() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let mut builder = SceneBuilder::new(context.clone());
    let [_, second] = ["first", "second"].map(|name| {
        let object = builder.spawn(name);
        builder.add_component(object, ComponentGlobalIlluminationVolume::default());
        object
    });
    let scene = builder.finish();
    let mut draws = DrawCollection::new(&context).expect("the white texture loads");
    draws.collect(&scene);
    assert!(crate::logging::has_warned(&format!(
        "second-light-volume:{}",
        scene.uuid(second)
    )));
}
