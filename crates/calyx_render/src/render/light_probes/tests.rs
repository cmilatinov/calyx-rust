use super::*;
use crate::assets::Asset;
use crate::render::{buffer_entry, read_buffer};
use crate::test_support::TestAssets;

#[test]
fn a_layout_puts_the_fewest_probes_no_further_apart_than_asked_inside_the_box() {
    let room = ProbeLayout::filling([vec3(-4.0, 0.0, -4.0), vec3(4.0, 3.0, 5.0)], 4.0);
    assert_eq!(room.counts, [2, 1, 3]);
    assert_eq!(room.spacing(), vec3(4.0, 3.0, 3.0));
    assert_eq!(room.position(0), vec3(-2.0, 1.5, -2.5));
    assert_eq!(room.position(1), vec3(2.0, 1.5, -2.5));
    assert_eq!(room.position(5), vec3(2.0, 1.5, 3.5));

    let flipped = ProbeLayout::filling([vec3(4.0, 3.0, 5.0), vec3(-4.0, 0.0, -4.0)], 4.0);
    assert_eq!(flipped, room);

    let flat = ProbeLayout::filling([Vec3::zeros(); 2], 4.0);
    assert_eq!(flat.counts, [1; 3]);

    let vast = ProbeLayout::filling([Vec3::zeros(), Vec3::repeat(1000.0)], 1.0);
    assert!(vast.probes() <= MAX_PROBES && vast.probes() > MAX_PROBES / 2);
}

/// The light in RGB, and the share of the sky in A, that `probe_light` gives at
/// each `(position, normal)` of `queries`.
fn light_at(context: &Registries, grid: &ProbeGrid, queries: &[(Vec3, Vec3)]) -> Vec<[f32; 4]> {
    const KERNEL: &str = r#"
//#include "engine/shaders/common/light_probes.wgsl"

@group(0) @binding(0) var<uniform> grid: ProbeGrid;
@group(0) @binding(1) var light: texture_2d<f32>;
@group(0) @binding(2) var distances: texture_2d<f32>;
@group(0) @binding(3) var probe_sampler: sampler;
@group(0) @binding(4) var<storage, read> queries: array<vec4f>;
@group(0) @binding(5) var<storage, read_write> values: array<vec4f>;

@compute @workgroup_size(1)
fn main(@builtin(global_invocation_id) id: vec3u) {
    let position = queries[id.x * 2u].xyz;
    let normal = queries[id.x * 2u + 1u].xyz;
    let probes = probe_light(
        grid, light, distances, probe_sampler, position, normal, normal, normal
    );
    // Under the test's sky a surface and its reflection see alike.
    values[id.x] = vec4f(probes.light, min(probes.sky, probes.mirrored_sky));
}
"#;
    let mut files = TestAssets::engine();
    let path = files.added_path("probe_light_test.wgsl");
    std::fs::write(&path, KERNEL).expect("the test kernel is writable");
    let shader = Shader::from_file(&files.registries(), &path)
        .expect("the test kernel compiles")
        .asset;
    let kernel = shader.compute_pipeline("main").expect("main is a kernel");
    let render_context = context.render_context();
    let device = render_context.device();
    let queries: Vec<[f32; 4]> = queries
        .iter()
        .flat_map(|(position, normal)| [position, normal])
        .map(|v| [v.x, v.y, v.z, 0.0])
        .collect();
    let storage = |size, usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage: wgpu::BufferUsages::STORAGE | usage,
            mapped_at_creation: false,
        })
    };
    let input = storage(queries.len() as u64 * 16, wgpu::BufferUsages::COPY_DST);
    let output = storage(queries.len() as u64 * 8, wgpu::BufferUsages::COPY_SRC);
    let queue = render_context.queue();
    queue.write_buffer(&input, 0, bytemuck::cast_slice(&queries));
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &kernel.bind_group_layouts[0],
        entries: &[
            buffer_entry(0, grid.uniform()),
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(grid.light()),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(grid.distance()),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(grid.sampler()),
            },
            buffer_entry(4, &input),
            buffer_entry(5, &output),
        ],
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&kernel.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(queries.len() as u32 / 2, 1, 1);
    }
    queue.submit(Some(encoder.finish()));
    read_buffer(render_context, &output)
}

/// A caller's own drawing: a world with nothing in it but a sky that is red
/// towards +X, green towards +Y and blue towards -Z. `inside` gives the probes
/// that see the backs of surfaces all around instead.
fn paint_sky(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    pictures: &ProbePictures,
    inside: impl Fn(Vec3) -> bool,
) {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(
            r#"
struct Out { @builtin(position) position: vec4f, @location(0) @interpolate(flat) color: vec4f }

@vertex
fn vs(@builtin(vertex_index) corner: u32, @builtin(instance_index) what: u32) -> Out {
    let at = vec2f(f32(corner & 1u), f32(corner >> 1u)) * 4.0 - 1.0;
    var color = vec4f(0.0, 0.0, 0.0, 60000.0);
    switch what {
        case 0u: { color.r = 1.0; }
        case 2u: { color.g = 1.0; }
        case 5u: { color.b = 1.0; }
        case 6u: { color = vec4f(9.0, 9.0, 9.0, -0.1); }
        default: {}
    }
    return Out(vec4f(at, 0.0, 1.0), color);
}

@fragment
fn fs(in: Out) -> @location(0) vec4f { return in.color; }
"#
            .into(),
        ),
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(ProbePictures::COLOR_FORMAT.into())],
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview: None,
        cache: None,
    });
    let mut pass = crate::render::RenderUtils::fullscreen_pass(encoder, pictures.color, "Test Sky");
    pass.set_pipeline(&pipeline);
    for (index, picture) in pictures.pictures.iter().enumerate() {
        let [x, y] = picture.corner.map(|corner| corner as f32);
        let size = pictures.size as f32;
        pass.set_viewport(x, y, size, size, 0.0, 1.0);
        let what = if inside(picture.position) {
            6
        } else {
            index as u32 % 6
        };
        pass.draw(0..3, what..what + 1);
    }
}

/// The grid of `layout` under [`paint_sky`]'s sky, measured `step` probes at a
/// time, and how many times it was.
fn sky_grid(
    context: &Registries,
    layout: ProbeLayout,
    step: u32,
    inside: impl Fn(Vec3) -> bool,
) -> (ProbeGrid, usize) {
    let render_context = context.render_context();
    let mut grid = ProbeGrid::new(render_context, layout, 1.0);
    let steps = measure_all(context, &mut grid, step, inside);
    (grid, steps)
}

/// Measures all of `grid` under [`paint_sky`]'s sky, and returns how many
/// steps it took.
fn measure_all(
    context: &Registries,
    grid: &mut ProbeGrid,
    step: u32,
    inside: impl Fn(Vec3) -> bool,
) -> usize {
    let render_context = context.render_context();
    let device = render_context.device();
    let renderer = ProbeRenderer::new(context, Default::default()).expect("the shader loads");
    let mut steps = 0;
    while !grid.is_complete() {
        steps += 1;
        let mut encoder = device.create_command_encoder(&Default::default());
        renderer.measure(
            render_context,
            &mut encoder,
            grid,
            step,
            |encoder, pictures| paint_sky(device, encoder, pictures, &inside),
        );
        render_context.queue().submit(Some(encoder.finish()));
    }
    steps
}

#[test]
fn a_callers_own_scene_lights_each_side_by_what_it_faces_however_many_steps_it_takes() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let layout = ProbeLayout::filling([Vec3::zeros(), vec3(12.0, 8.0, 8.0)], 4.0);
    let queries = [
        (vec3(5.0, 3.0, 2.0), Vec3::x()),
        (vec3(11.0, 7.0, 6.5), Vec3::y()),
        (vec3(1.0, 1.0, 7.0), -Vec3::z()),
        (vec3(6.0, 4.0, 4.0), -Vec3::x()),
        (vec3(13.0, 4.0, 4.0), Vec3::x()),
    ];
    let (at_once, steps) = sky_grid(&context, layout, 100, |_| false);
    assert_eq!(steps, 1);
    let light = light_at(&context, &at_once, &queries);
    // One side of the cube around a point sends 0.554 of the light that a
    // surface facing it can get, and each side next to it 0.111. Linear filtering between a
    // tile's few texels flattens the peak a little.
    let expected = [
        [0.554, 0.111, 0.111],
        [0.111, 0.554, 0.111],
        [0.111, 0.111, 0.554],
        [0.0, 0.111, 0.111],
        // Outside the box.
        [0.0; 3],
    ];
    for (light, expected) in light.iter().zip(expected) {
        for channel in 0..3 {
            assert!(
                (light[channel] - expected[channel]).abs() < 0.04,
                "expected {expected:?}, got {light:?}"
            );
        }
        assert!((light[3] - 1.0).abs() < 0.001, "all is sky, got {light:?}");
    }

    let (in_steps, steps) = sky_grid(&context, layout, 5, |_| false);
    assert_eq!(steps, 3, "12 probes, 5 at a time");
    assert_eq!(light_at(&context, &in_steps, &queries), light);
}

#[test]
fn only_the_probes_asked_for_are_measured() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let layout = ProbeLayout::filling([Vec3::zeros(), vec3(12.0, 4.0, 4.0)], 4.0);
    // At each of the three probes.
    let queries = [2.0, 6.0, 10.0].map(|x| (vec3(x, 2.0, 2.0), Vec3::y()));
    let (all, _) = sky_grid(&context, layout, 16, |_| false);
    let expected = light_at(&context, &all, &queries);

    let mut some = ProbeGrid::with_probes(context.render_context(), layout, 1.0, vec![2, 0, 7]);
    let steps = measure_all(&context, &mut some, 1, |position| {
        assert_ne!(position, layout.position(1));
        false
    });
    assert_eq!(steps, 2, "the grid has no probe 7");
    let light = light_at(&context, &some, &queries);
    for (light, expected) in light.iter().zip(&expected) {
        assert!(
            (0..4).all(|channel| (light[channel] - expected[channel]).abs() < 0.01),
            "the measured probes light it, got {light:?}, not {expected:?}"
        );
    }

    let mut none = ProbeGrid::with_probes(context.render_context(), layout, 1.0, vec![]);
    assert_eq!(measure_all(&context, &mut none, 1, |_| false), 0);
    assert_eq!(
        light_at(&context, &none, &queries),
        [[0.0, 0.0, 0.0, 1.0]; 3]
    );
}

#[test]
fn a_probe_inside_an_object_is_left_out() {
    let assets = TestAssets::engine();
    let context = assets.registries();
    let layout = ProbeLayout::filling([Vec3::zeros(), vec3(8.0, 4.0, 4.0)], 4.0);
    // Between the probes, and exactly above the one that is left out.
    let queries = [
        (vec3(2.5, 2.0, 2.0), Vec3::x()),
        (vec3(2.0, 2.0, 2.0), Vec3::y()),
    ];
    let (open, _) = sky_grid(&context, layout, 16, |_| false);
    let (blocked, _) = sky_grid(&context, layout, 16, |position| position.x < 4.0);
    let light = light_at(&context, &blocked, &queries);
    let expected = light_at(&context, &open, &queries);
    for (light, expected) in light.iter().zip(&expected) {
        assert!(
            (0..4).all(|channel| (light[channel] - expected[channel]).abs() < 0.01),
            "the open probe lights it alone, got {light:?}, not {expected:?}"
        );
    }
}
