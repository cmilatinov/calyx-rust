//! TAA in a rendered view: what the jitter touches, what the image settles
//! to, and what is left behind a moving object.

use super::*;
use crate::component::{AntiAliasingMethod, ComponentAntiAliasing, OutlineStyle};
use crate::render::GBufferView;

const SIZE: (u32, u32) = (64, 64);

/// An image as display-linear RGB, by row.
type Linear = Vec<[f32; 3]>;

fn anti_aliasing(method: AntiAliasingMethod) -> ComponentAntiAliasing {
    ComponentAntiAliasing {
        method,
        sharpness: 0.0,
        ..Default::default()
    }
}

fn spawn_volume(builder: &mut SceneBuilder, settings: ComponentAntiAliasing) -> GameObject {
    let volume = builder.spawn("volume");
    builder.add_component(volume, ComponentGlobalPostProcessVolume::default());
    builder.add_component(volume, settings);
    volume
}

/// One frame of a view that is drawn every frame.
fn draw(renderer: &mut SceneRenderer, (camera, transform): &(Camera, Transform), scene: &Scene) {
    renderer.render_scene_base(
        &SceneView {
            continuous: true,
            ..SceneView::new(camera, transform)
        },
        scene,
        None,
        None,
    );
    renderer.finalize_scene();
}

fn linear(renderer: &SceneRenderer, context: &Registries) -> Linear {
    read_scene_texture(renderer, context.render_context())
        .pixels()
        .map(|pixel| {
            [0, 1, 2].map(|channel| {
                let encoded = pixel[channel] as f32 / 255.0;
                if encoded <= 0.04045 {
                    encoded / 12.92
                } else {
                    ((encoded + 0.055) / 1.055).powf(2.4)
                }
            })
        })
        .collect()
}

/// The largest difference of a channel, by pixel.
fn differences(a: &Linear, b: &Linear) -> Vec<f32> {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(a, b)| {
            (0..3)
                .map(|channel| (a[channel] - b[channel]).abs())
                .fold(0.0, f32::max)
        })
        .collect()
}

fn largest(differences: &[f32]) -> f32 {
    differences.iter().copied().fold(0.0, f32::max)
}

/// `image`, `factor` times [`SIZE`], averaged down to it.
fn averaged_down(image: &Linear, factor: u32) -> Linear {
    let (width, height) = SIZE;
    let texel = |x: u32, y: u32| image[(y * width * factor + x) as usize];
    (0..width * height)
        .map(|index| {
            let (x, y) = (index % width * factor, index / width * factor);
            let mut sum = [0.0; 3];
            for (dx, dy) in (0..factor * factor).map(|at| (at % factor, at / factor)) {
                for (sum, value) in sum.iter_mut().zip(texel(x + dx, y + dy)) {
                    *sum += value / (factor * factor) as f32;
                }
            }
            sum
        })
        .collect()
}

/// A turned bright cube, a thin rail and a dark backdrop, all unlit.
fn edges(context: &Registries, method: AntiAliasingMethod) -> SceneBuilder {
    let cube = context.assets().cube().expect("missing cube mesh");
    let bright = unlit_material(context, "test/taa_bright", [0.9, 0.7, 0.3, 1.0]);
    let dark = unlit_material(context, "test/taa_dark", [0.05, 0.05, 0.1, 1.0]);
    let mut builder = SceneBuilder::new(context.clone());
    spawn_volume(&mut builder, anti_aliasing(method));
    spawn_box(
        &mut builder,
        "backdrop",
        &cube,
        &dark,
        vec3(0.0, 0.0, 3.0),
        vec3(40.0, 40.0, 0.1),
    );
    for (name, scale, turn, x) in [
        ("cube", vec3(1.4, 1.4, 0.4), 0.3f32, -0.8),
        ("rail", vec3(0.25, 4.0, 0.25), 0.15, 1.2),
    ] {
        let object = spawn_box(&mut builder, name, &cube, &bright, Vec3::zeros(), scale);
        builder.set_transform(
            object,
            glm::translation(&vec3(x, 0.0, 0.0))
                * glm::rotation(turn, &vec3(0.0, 0.0, 1.0))
                * glm::scaling(&scale),
        );
    }
    builder
}

#[test]
fn a_still_view_settles_to_the_supersampled_image() {
    const FACTOR: u32 = 8;
    let assets = TestAssets::engine().copied();
    write_unlit_shader(&assets);
    let context = assets.registries();
    let scene = edges(&context, AntiAliasingMethod::Taa).finish();
    let camera = front_camera(1.0, 5.0);

    let mut plain = edges(&context, AntiAliasingMethod::Taa).finish();
    let volume = plain
        .objects()
        .find(|object| plain.name(*object) == "volume")
        .expect("the volume exists");
    plain.set_component_enabled::<ComponentAntiAliasing>(volume, false);
    let mut large = renderer(&context, 1, (SIZE.0 * FACTOR, SIZE.1 * FACTOR));
    draw(&mut large, &camera, &plain);
    let reference = averaged_down(&linear(&large, &context), FACTOR);

    for samples in [1, 4] {
        if !renders_at(context.render_context(), samples) {
            continue;
        }
        let mut renderer = renderer(&context, samples, SIZE);
        draw(&mut renderer, &camera, &scene);
        let first = differences(&linear(&renderer, &context), &reference);
        for _ in 1..64 {
            draw(&mut renderer, &camera, &scene);
        }
        let settled = differences(&linear(&renderer, &context), &reference);
        let total = |differences: &[f32]| differences.iter().sum::<f32>();
        assert!(largest(&settled) < 0.12, "{}", largest(&settled));
        if samples == 1 {
            assert!(largest(&first) > 0.25, "one frame alone is aliased");
            assert!(total(&settled) < 0.35 * total(&first));
        }

        // It holds still once settled.
        let before = linear(&renderer, &context);
        draw(&mut renderer, &camera, &scene);
        let step = largest(&differences(&before, &linear(&renderer, &context)));
        assert!(step < 0.05, "a settled image flickers by {step}");
    }
}

#[test]
fn a_moving_object_leaves_no_trail() {
    let assets = TestAssets::engine().copied();
    write_unlit_shader(&assets);
    let context = assets.registries();
    let cube = context.assets().cube().expect("missing cube mesh");
    let mover = unlit_material(&context, "test/taa_mover", [1.0, 1.0, 1.0, 1.0]);
    let mut builder = edges(&context, AntiAliasingMethod::Taa);
    let object = spawn_box(
        &mut builder,
        "mover",
        &cube,
        &mover,
        Vec3::zeros(),
        Vec3::repeat(0.8),
    );
    let mut scene = builder.finish();
    let camera = front_camera(1.0, 5.0);
    let place = |scene: &mut Scene, step: u32| {
        let position = vec3(-2.0 + 0.25 * step as f32, 0.1, -1.0);
        scene.set_transform(
            object,
            &(glm::translation(&position) * glm::scaling(&Vec3::repeat(0.8))),
        );
    };

    let mut moving = renderer(&context, 1, SIZE);
    place(&mut scene, 0);
    for _ in 0..32 {
        draw(&mut moving, &camera, &scene);
    }
    for step in 1..=16 {
        place(&mut scene, step);
        draw(&mut moving, &camera, &scene);
    }
    let mut images = Vec::new();
    for _ in 0..32 {
        images.push(linear(&moving, &context));
        draw(&mut moving, &camera, &scene);
    }

    // The same view with nothing to remember.
    let mut still = renderer(&context, 1, SIZE);
    for _ in 0..64 {
        draw(&mut still, &camera, &scene);
    }
    let clean = linear(&still, &context);
    // Away from edges, which take the frames to settle that they take in any
    // view, a pixel the object left shows only what is there now.
    let flat: Vec<bool> = (0..clean.len())
        .map(|index| {
            let (x, y) = (index as u32 % SIZE.0, index as u32 / SIZE.0);
            (x.saturating_sub(2)..(x + 3).min(SIZE.0)).all(|x| {
                (y.saturating_sub(2)..(y + 3).min(SIZE.1)).all(|y| {
                    clean[(y * SIZE.0 + x) as usize]
                        .iter()
                        .zip(clean[index])
                        .all(|(a, b)| (a - b).abs() < 0.01)
                })
            })
        })
        .collect();
    assert!(flat.iter().filter(|flat| **flat).count() > clean.len() / 2);
    for (frame, image) in images.iter().enumerate() {
        let differences = differences(image, &clean);
        let trail = differences
            .iter()
            .zip(&flat)
            .filter(|(_, flat)| **flat)
            .fold(0.0, |largest: f32, (difference, _)| {
                largest.max(*difference)
            });
        if frame >= 2 {
            assert!(trail < 0.01, "a trail of {trail} after {frame} frames");
        }
    }
    let settled = largest(&differences(&images[31], &clean));
    assert!(settled < 0.15, "the edges settle to within {settled}");
}

#[test]
fn a_turning_object_keeps_its_thin_lines() {
    let assets = TestAssets::engine().copied();
    write_unlit_shader(&assets);
    let context = assets.registries();
    let cube = context.assets().cube().expect("missing cube mesh");
    let bright = unlit_material(&context, "test/taa_plate", [0.9, 0.9, 0.9, 1.0]);
    let dark = unlit_material(&context, "test/taa_line", [0.0, 0.0, 0.0, 1.0]);
    let mut builder = SceneBuilder::new(context.clone());
    spawn_volume(&mut builder, anti_aliasing(AntiAliasingMethod::Taa));
    spawn_box(
        &mut builder,
        "backdrop",
        &cube,
        &bright,
        vec3(0.0, 0.0, 3.0),
        vec3(40.0, 40.0, 0.1),
    );
    let parts = [
        (&bright, Vec3::zeros(), vec3(3.0, 3.0, 0.02)),
        (&dark, vec3(0.0, 0.9, -0.03), vec3(2.6, 0.12, 0.02)),
    ]
    .map(|(material, position, scale)| {
        let object = spawn_box(&mut builder, "part", &cube, material, position, scale);
        (object, position, scale)
    });
    let mut scene = builder.finish();
    // A tilted plate with a line up its slope: the nearer pixels are along
    // the line, and their vectors are off across it.
    let turn = |scene: &mut Scene, step: u32| {
        let pose = glm::rotation(0.05 * step as f32, &vec3(0.0, 0.0, 1.0))
            * glm::rotation(0.9, &vec3(0.0, 1.0, 0.0));
        for (object, position, scale) in parts {
            scene.set_transform(
                object,
                &(pose * glm::translation(&position) * glm::scaling(&scale)),
            );
        }
    };
    let camera = front_camera(1.0, 5.0);

    const STEPS: u32 = 60;
    let mut turning = renderer(&context, 1, SIZE);
    for step in 0..=STEPS {
        turn(&mut scene, step);
        draw(&mut turning, &camera, &scene);
    }
    let mut still = renderer(&context, 1, SIZE);
    for _ in 0..64 {
        draw(&mut still, &camera, &scene);
    }
    let clean = linear(&still, &context);
    let line: Vec<usize> = (0..clean.len())
        .filter(|index| clean[*index][0] < 0.5)
        .collect();
    let turned = linear(&turning, &context);
    let error = line
        .iter()
        .map(|index| (turned[*index][0] - clean[*index][0]).abs())
        .sum::<f32>()
        / line.len() as f32;
    assert!(error < 0.18, "the line faded by {error}");
}

#[test]
fn the_ink_around_an_object_moves_with_it_over_shallow_ground() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let cube = context.assets().cube().expect("missing cube mesh");
    let glowing = |name: &str, outline_style: u32| {
        pbr_material_with(
            &context,
            name,
            vec![
                (
                    "base_color_factor",
                    ShaderVariableValue::Color([0.0, 0.0, 0.0, 1.0]),
                ),
                (
                    "emission_color",
                    ShaderVariableValue::Color([1.0, 1.0, 1.0, 1.0]),
                ),
                ("emission_strength", ShaderVariableValue::Float(1.0)),
                ("outline_style", ShaderVariableValue::Uint(outline_style)),
            ],
        )
    };
    let ground = glowing("test/taa_ground", 0);
    let inked = glowing("test/taa_inked", 1);
    let mut builder = SceneBuilder::new(context.clone());
    let volume = spawn_volume(&mut builder, anti_aliasing(AntiAliasingMethod::Taa));
    builder.add_component(
        volume,
        ComponentOutline {
            styles: vec![OutlineStyle {
                width: 4.0,
                ..Default::default()
            }],
            ..Default::default()
        },
    );
    for (material, position, scale) in [
        (&ground, vec3(0.0, -1.0, 40.0), vec3(200.0, 0.02, 100.0)),
        (&ground, vec3(0.0, 0.0, 90.0), vec3(400.0, 400.0, 0.1)),
        (&inked, vec3(0.0, -0.4, 0.0), Vec3::repeat(1.2)),
    ] {
        spawn_box(&mut builder, "box", &cube, material, position, scale);
    }
    let scene = builder.finish();
    // Past the box, so it moves against the ground behind it.
    let camera = |step: u32| {
        let (camera, transform) = front_camera(1.0, 4.0);
        let position = vec3(-1.5 + 0.1 * step as f32, 0.4, -4.0);
        let transform = Transform::from_components(position, transform.rotation, transform.scale);
        (camera, transform)
    };

    const STEPS: u32 = 25;
    let mut passing = renderer(&context, 1, SIZE);
    for step in 0..=STEPS {
        draw(&mut passing, &camera(step), &scene);
    }
    let mut still = renderer(&context, 1, SIZE);
    for _ in 0..64 {
        draw(&mut still, &camera(STEPS), &scene);
    }
    let clean = linear(&still, &context);
    let passed = linear(&passing, &context);
    let ink: Vec<usize> = (0..clean.len())
        .filter(|index| clean[*index][0] < 0.4)
        .collect();
    assert!(ink.len() > 60, "{} pixels of ink", ink.len());
    let lost = ink
        .iter()
        .filter(|index| (passed[**index][0] - clean[**index][0]).abs() > 0.3)
        .count();
    assert!(lost < 16, "{lost} of {} pixels of ink are lost", ink.len());
}

#[test]
fn the_jitter_leaves_object_ids_and_motion_vectors_alone() {
    let assets = TestAssets::engine().copied();
    write_unlit_shader(&assets);
    let context = assets.registries();
    let scene = edges(&context, AntiAliasingMethod::Taa).finish();
    let without = edges(&context, AntiAliasingMethod::Fxaa).finish();
    let camera = front_camera(1.0, 5.0);
    let ids = |renderer: &SceneRenderer| {
        let target = &renderer.targets.scene_object_id_texture;
        // Along the edges of the turned cube and the rail.
        (0..SIZE.0)
            .flat_map(|x| [(x, 20), (x, 32)])
            .map(|pixel| read_texel(context.render_context(), target, pixel))
            .collect::<Vec<_>>()
    };
    let mut plain = renderer(&context, 1, SIZE);
    draw(&mut plain, &camera, &without);
    assert_eq!(plain.jittered_frames, 0, "FXAA jitters nothing");
    let expected = ids(&plain);

    let mut jittered = renderer(&context, 1, SIZE);
    for frame in 0..Jitter::LENGTH {
        draw(&mut jittered, &camera, &scene);
        assert_eq!(jittered.jittered_frames, frame + 1);
        assert_eq!(ids(&jittered), expected, "frame {frame}");
        let vectors = jittered.motion_vectors.target().expect("TAA reads them");
        for pixel in [(2, 2), (20, 32), (24, 20), (46, 32), (63, 63)] {
            let texel = read_texel(context.render_context(), vectors, pixel);
            let vector =
                [0, 2].map(|at| half_to_f32(u16::from_le_bytes([texel[at], texel[at + 1]])));
            assert_eq!(
                vector,
                [0.0, 0.0],
                "a still view has no motion at {pixel:?}, frame {frame}"
            );
        }
    }
}

#[test]
fn a_view_drawn_once_gets_fxaa_in_place_of_taa() {
    let assets = TestAssets::engine().copied();
    write_unlit_shader(&assets);
    let context = assets.registries();
    let taa = edges(&context, AntiAliasingMethod::Taa).finish();
    let fxaa = edges(&context, AntiAliasingMethod::Fxaa).finish();
    let camera = front_camera(1.0, 5.0);
    let image = |renderer: &SceneRenderer| read_scene_texture(renderer, context.render_context());
    let mut plain = renderer(&context, 1, SIZE);
    draw(&mut plain, &camera, &fxaa);
    let expected = image(&plain);

    // Also after the renderer blended frames of the same scene.
    let mut once = renderer(&context, 1, SIZE);
    for round in 0..2 {
        once.render_scene_base(&SceneView::new(&camera.0, &camera.1), &taa, None, None);
        once.finalize_scene();
        assert_eq!(image(&once), expected, "round {round}");
        assert!(once.motion_vectors.target().is_none());
        for _ in 0..3 {
            draw(&mut once, &camera, &taa);
        }
        assert_ne!(image(&once), expected, "TAA runs in a continuous view");
    }

    // A G-buffer target shows without jitter, as nothing would blend it away.
    let albedo = |scene: &Scene, frames: u32| {
        let mut renderer = renderer(&context, 1, SIZE);
        renderer.jittered_frames = frames;
        renderer.render_scene_base(
            &SceneView {
                continuous: true,
                gbuffer_view: Some(GBufferView::Albedo),
                ..SceneView::new(&camera.0, &camera.1)
            },
            scene,
            None,
            None,
        );
        renderer.finalize_scene();
        image(&renderer)
    };
    assert_eq!(albedo(&taa, 3), albedo(&fxaa, 0));
}

#[test]
fn nothing_of_the_old_view_shows_after_a_reset() {
    let assets = TestAssets::engine().copied();
    write_unlit_shader(&assets);
    let context = assets.registries();
    let scene = edges(&context, AntiAliasingMethod::Taa).finish();
    let other = edges(&context, AntiAliasingMethod::Taa).finish();
    let start = front_camera(1.0, 5.0);
    let cut = front_camera(1.0, 30.0);
    let settled = || {
        let mut renderer = renderer(&context, 1, SIZE);
        for _ in 0..12 {
            draw(&mut renderer, &start, &scene);
        }
        renderer
    };
    // The first frame of a new renderer with the same jitter.
    let fresh = |jittered_frames, view: &(Camera, Transform), scene: &Scene, size| {
        let mut renderer = renderer(&context, 1, size);
        renderer.jittered_frames = jittered_frames;
        draw(&mut renderer, view, scene);
        read_scene_texture(&renderer, context.render_context())
    };
    let check =
        |what: &str, mut renderer: SceneRenderer, view: &(Camera, Transform), scene: &Scene| {
            let expected = fresh(
                renderer.jittered_frames,
                view,
                scene,
                renderer.scene_texture_size(),
            );
            draw(&mut renderer, view, scene);
            assert_eq!(
                read_scene_texture(&renderer, context.render_context()),
                expected,
                "{what}"
            );
        };

    check("another scene", settled(), &start, &other);
    check("a cut", settled(), &cut, &scene);
    let mut resized = settled();
    resized.resize_textures(80, 72);
    check("a resize", resized, &start, &scene);
    let mut switched = settled();
    switched.render_scene_base(&SceneView::new(&start.0, &start.1), &scene, None, None);
    switched.finalize_scene();
    check("TAA switched on again", switched, &start, &scene);
}

#[test]
fn taa_runs_last_in_place_of_fxaa() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let mut renderer = renderer(&context, 1, SIZE);
    let mut builder = SceneBuilder::new(context.clone());
    let volume = spawn_volume(&mut builder, anti_aliasing(AntiAliasingMethod::Taa));
    builder.add_component(volume, ComponentOutline::default());
    let scene = builder.finish();
    draw(&mut renderer, &front_camera(1.0, 5.0), &scene);
    let passes = renderer.post_process().passes();
    let names: Vec<&str> = renderer
        .last_post_process_plan()
        .passes
        .iter()
        .map(|planned| passes[planned.pass].name())
        .collect();
    assert_eq!(names, ["tonemap", "outline", "taa"]);
}
