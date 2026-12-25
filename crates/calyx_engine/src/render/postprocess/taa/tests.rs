//! The jitter sequence, and when the pass's history starts again.

use super::*;
use crate::component::ComponentTonemap;
use crate::render::Camera;
use crate::test_support::TestAssets;
use nalgebra_glm::{vec4, Vec4};

const SIZE: (u32, u32) = (16, 8);

fn taa_on() -> PostProcessSettings {
    PostProcessSettings::default().with(ComponentAntiAliasing {
        method: AntiAliasingMethod::Taa,
        ..Default::default()
    })
}

/// Where `point` shows through `projection`, in pixels.
fn pixel(projection: &Mat4, point: &Vec4) -> [f32; 2] {
    let clip = projection * point;
    [
        (clip.x / clip.w * 0.5 + 0.5) * SIZE.0 as f32,
        (0.5 - clip.y / clip.w * 0.5) * SIZE.1 as f32,
    ]
}

#[test]
fn the_jitter_covers_the_pixel_and_repeats() {
    let camera = Camera::new(2.0, 1.0, 0.1, 100.0);
    let near = vec4(0.1, 0.2, 1.0, 1.0);
    let far = vec4(-10.0, 5.0, 50.0, 1.0);
    let shifts: Vec<[f32; 2]> = (0..Jitter::LENGTH)
        .map(|frame| {
            let jittered = Jitter::of_frame(frame, SIZE).apply_to(&camera.projection);
            let shift = |point: &Vec4| {
                let (now, still) = (pixel(&jittered, point), pixel(&camera.projection, point));
                [now[0] - still[0], now[1] - still[1]]
            };
            let (near_shift, far_shift) = (shift(&near), shift(&far));
            for axis in 0..2 {
                assert!(
                    (near_shift[axis] - far_shift[axis]).abs() < 1e-3,
                    "the whole image shifts alike: {near_shift:?} and {far_shift:?}"
                );
                assert!(near_shift[axis].abs() < 0.5, "{near_shift:?}");
            }
            let depth = |projection: &Mat4| {
                let clip = projection * near;
                clip.z / clip.w
            };
            assert_eq!(depth(&jittered), depth(&camera.projection));
            near_shift
        })
        .collect();
    for axis in 0..2 {
        let mean = shifts.iter().map(|shift| shift[axis]).sum::<f32>() / shifts.len() as f32;
        assert!(mean.abs() < 0.07, "the image stays centered: {mean}");
        for half in [-1.0, 1.0] {
            let count = shifts
                .iter()
                .filter(|shift| shift[axis] * half > 0.0)
                .count();
            assert!(count >= 3, "both halves of the pixel are sampled");
        }
    }
    assert_eq!(
        Jitter::of_frame(3, SIZE),
        Jitter::of_frame(3 + Jitter::LENGTH, SIZE)
    );
}

#[test]
fn a_position_rebuilt_from_a_jittered_pixel_is_where_the_surface_is() {
    let camera = Camera::new(2.0, 1.0, 0.1, 100.0);
    let planes = CameraPlanes {
        near: camera.near_plane,
        far: camera.far_plane,
        tan_half_fov: CameraPlanes::tan_half_fov_of(&camera.projection),
    };
    let surface = vec4(3.0, -2.0, 20.0, 1.0);
    for frame in 0..Jitter::LENGTH {
        let jitter = Jitter::of_frame(frame, SIZE);
        let clip = jitter.apply_to(&camera.projection) * surface;
        // As `camera_view_position` of `camera_planes.wgsl` rebuilds it.
        let z = planes.linear_depth(clip.z / clip.w);
        let rebuilt = vec4(
            clip.x / clip.w * planes.tan_half_fov[0] * z,
            clip.y / clip.w * planes.tan_half_fov[1] * z,
            z,
            1.0,
        );
        let position = jitter.remove_from_view(&planes) * rebuilt;
        assert!((position - surface).norm() < 1e-3, "{position:?}");
        assert!((rebuilt - surface).norm() > 0.01, "the jitter would show");
    }
}

#[test]
fn a_camera_that_jumps_or_turns_far_in_one_frame_cuts() {
    let start = nalgebra_glm::translation(&vec3(1.0, 2.0, 3.0));
    let turned = |degrees: f32| start * nalgebra_glm::rotation(degrees.to_radians(), &Vec3::y());
    let rolled = |degrees: f32| start * nalgebra_glm::rotation(degrees.to_radians(), &Vec3::z());
    let moved = |by: f32| nalgebra_glm::translation(&vec3(by, 0.0, 0.0)) * start;
    for (now, cut) in [
        (start, false),
        (turned(20.0), false),
        (turned(40.0), true),
        (rolled(40.0), true),
        (moved(5.0), false),
        (moved(15.0), true),
    ] {
        assert_eq!(is_cut(&start, &now), cut, "{now}");
    }
}

fn target(
    render_context: &Arc<RenderContext>,
    size: (u32, u32),
    format: wgpu::TextureFormat,
) -> RenderTarget {
    RenderTarget::new(
        render_context.clone(),
        &wgpu::TextureDescriptor {
            label: Some("taa_test"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
    )
}

#[test]
fn the_history_starts_again_in_another_scene_on_a_cut_and_once_released() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let render_context = context.render_context().clone();
    let mut pass = TaaPass::new(&context).expect("TAA loads");
    assert_eq!(pass.blended_frames(), 0);

    let frame = |pass: &mut TaaPass, scene: SceneId, view_to_world: Mat4, size| {
        let pass_context = PassContext {
            render_context: &render_context,
            size,
            camera: CameraPlanes::default(),
            view_to_world,
            scene: Some(scene),
        };
        let color = wgpu::TextureFormat::Rgba16Float;
        let input = target(&render_context, size, color);
        let output = target(&render_context, size, color);
        let depth = target(&render_context, size, wgpu::TextureFormat::Depth32Float);
        let velocity = target(&render_context, size, wgpu::TextureFormat::Rg16Float);
        pass.prepare(&pass_context, &taa_on());
        let mut encoder = render_context
            .device()
            .create_command_encoder(&Default::default());
        pass.record(
            &pass_context,
            &mut encoder,
            PassIo {
                counts: &mut None,
                input: &input,
                output: &output,
                depth: Some(&depth),
                particle_depth: None,
                normals: None,
                albedo: None,
                gbuffer_depth: None,
                material: None,
                velocity: Some(&velocity),
            },
        )
        .expect("the TAA shaders have pipelines");
        render_context.queue().submit(Some(encoder.finish()));
        pass.blended_frames()
    };

    let (first, second) = (context.scene().id(), context.scene().id());
    let still = Mat4::identity();
    assert_eq!(frame(&mut pass, first, still, SIZE), 1);
    assert_eq!(frame(&mut pass, first, still, SIZE), 2);
    let moved = nalgebra_glm::translation(&vec3(0.5, 0.0, 0.0));
    assert_eq!(frame(&mut pass, first, moved, SIZE), 3, "movement goes on");

    assert_eq!(frame(&mut pass, second, moved, SIZE), 1, "another scene");
    assert_eq!(frame(&mut pass, second, moved, SIZE), 2);

    let cut = nalgebra_glm::translation(&vec3(100.0, 0.0, 0.0));
    assert_eq!(frame(&mut pass, second, cut, SIZE), 1, "a cut");
    assert_eq!(frame(&mut pass, second, cut, SIZE), 2);

    // As the chain does on a resize, and on a frame the pass does not run in.
    pass.release_targets();
    assert_eq!(pass.blended_frames(), 0);
    assert_eq!(frame(&mut pass, second, cut, (32, 24)), 1, "a resize");
}

#[test]
fn the_pass_runs_only_for_its_own_method() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let taa = TaaPass::new(&context).expect("TAA loads");
    let fxaa = super::super::FxaaPass::new(&context).expect("FXAA loads");
    let runs = |settings: &PostProcessSettings| (fxaa.enabled(settings), taa.enabled(settings));
    let off = PostProcessSettings::default().with(ComponentTonemap::default());
    assert_eq!(runs(&off), (false, false));
    let default = PostProcessSettings::default().with(ComponentAntiAliasing::default());
    assert_eq!(runs(&default), (true, false));
    assert_eq!(runs(&taa_on()), (false, true));
}

#[test]
fn both_shaders_read_the_rust_uniform() {
    for shader in ["taa_resolve", "taa_sharpen"] {
        let source = crate::render::test_kernel::preprocess(&format!(
            "//#include \"engine/shaders/postprocess/{shader}.wgsl\"\n"
        ))
        .expect("the shader preprocesses");
        let module = naga::front::wgsl::parse_str(&source).expect("the shader parses");
        let (size, members) = crate::render::test_kernel::wgsl_layout(&module, "TaaUniform");
        assert_eq!(size as usize, size_of::<TaaUniform>());
        assert_eq!(
            members,
            [("current_weight", 0), ("sharpness", 4)]
                .map(|(name, offset)| (name.to_string(), offset))
        );
    }
}
