use super::super::Shader;
use crate::render::shader::test_probe::{
    draw, material_shader, options, reload_error_messages, uniform, write_and_reload, Target,
};
use crate::test_support::TestAssets;

const NAME: &str = "reload_probe";

/// A full-screen shader with one uniform; `color` is its fragment color.
fn shader_source(color: &str) -> String {
    format!(
        r#"
struct Tint {{ color: vec4f }}
@group(0) @binding(0) var<uniform> tint: Tint;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {{
    let uv = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(uv * 2.0 - 1.0, 0.0, 1.0);
}}

@fragment
fn fs_main() -> @location(0) vec4f {{
    return tint.color * {color};
}}
"#
    )
}

const NO_FRAGMENT: &str = r#"
struct Tint { color: vec4f }
@group(0) @binding(0) var<uniform> tint: Tint;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return tint.color;
}
"#;

const MOVED_BINDING: &str = r#"
struct Tint { color: vec4f }
@group(0) @binding(1) var<uniform> tint: Tint;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(0.0, 0.0, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4f {
    return tint.color;
}
"#;

/// Same entry points and bindings, but the vertex stage reads a vertex
/// attribute that a full-screen draw has no buffer for, so wgpu rejects
/// its pipeline.
const NEEDS_A_VERTEX_BUFFER: &str = r#"
struct Tint { color: vec4f }
@group(0) @binding(0) var<uniform> tint: Tint;

@vertex
fn vs_main(@location(0) position: vec3f) -> @builtin(position) vec4f {
    return vec4f(position, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4f {
    return tint.color;
}
"#;

fn entry_points(shader: &Shader) -> Vec<String> {
    shader
        .module
        .entry_points
        .iter()
        .map(|entry_point| entry_point.name.clone())
        .collect()
}

/// An empty write, a version without `fs_main` and a version with a
/// moved binding are each refused and keep the running shader; a valid
/// edit that keeps the layout reloads.
#[test]
fn a_reload_that_would_break_the_running_shader_keeps_it() {
    let assets = TestAssets::engine().copied();
    let path = assets.engine_root().join(format!("{NAME}.wgsl"));
    std::fs::write(&path, shader_source("1.0")).expect("the shader is writable");
    let context = assets.registries();
    let context = context;
    let shader = context
        .assets()
        .load::<Shader>(NAME)
        .expect("the shader loads");
    assert!(shader.read().pipeline(&options()).is_some());
    let expected = vec!["vs_main".to_string(), "fs_main".to_string()];

    write_and_reload(&context, &path, "");
    assert_eq!(entry_points(&shader.read()), expected);
    assert!(shader.read().pipeline(&options()).is_some());
    assert!(
        reload_error_messages(&context).is_empty(),
        "an empty write is in progress"
    );

    write_and_reload(&context, &path, NO_FRAGMENT);
    assert_eq!(entry_points(&shader.read()), expected);
    assert!(shader.read().pipeline(&options()).is_some());
    let errors = reload_error_messages(&context);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("fs_main"), "{errors:?}");
    assert!(errors[0].contains("restart"), "{errors:?}");

    write_and_reload(&context, &path, MOVED_BINDING);
    assert_eq!(entry_points(&shader.read()), expected);
    assert!(shader.read().pipeline(&options()).is_some());
    let errors = reload_error_messages(&context);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("group 0 binding"), "{errors:?}");

    write_and_reload(&context, &path, &shader_source("0.5"));
    assert!(shader.read().source.contains("0.5"));
    assert!(shader.read().pipeline(&options()).is_some());
    assert!(reload_error_messages(&context).is_empty());
}

/// A reload wgpu rejects the pipeline of keeps drawing with the pipeline
/// the shader built before, and a shader with none skips the draw.
#[test]
fn a_pipeline_wgpu_rejects_keeps_the_previous_one_or_none() {
    let assets = TestAssets::engine().copied();
    let path = assets.engine_root().join(format!("{NAME}.wgsl"));
    std::fs::write(&path, shader_source("1.0")).expect("the shader is writable");
    let context = assets.registries();
    let context = context;
    let shader = context
        .assets()
        .load::<Shader>(NAME)
        .expect("the shader loads");
    let before = shader.read().pipeline(&options()).expect("a pipeline");

    write_and_reload(&context, &path, NEEDS_A_VERTEX_BUFFER);
    assert!(reload_error_messages(&context).is_empty());
    assert_eq!(shader.read().pipeline(&options()), Some(before));

    let fresh = assets.engine_root().join("fresh_probe.wgsl");
    std::fs::write(&fresh, NEEDS_A_VERTEX_BUFFER).expect("the shader is writable");
    use crate::assets::Asset;
    let fresh = Shader::from_file(&context, &fresh)
        .expect("the shader loads")
        .asset;
    assert!(fresh.pipeline(&options()).is_none());
}

/// The probe shader with its tint uniform renumbered to binding 1 and
/// declared after a helper function.
const RENUMBERED: &str = r#"
struct Tint { color: vec4f }

fn tinted() -> vec4f {
    return tint.color;
}

@group(0) @binding(1) var<uniform> tint: Tint;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let uv = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(uv * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4f {
    return tinted();
}
"#;

/// The probe shader with a second uniform its renderer knows nothing of.
const UNKNOWN_BINDING: &str = r#"
struct Tint { color: vec4f }
@group(0) @binding(0) var<uniform> tint: Tint;
@group(0) @binding(1) var<uniform> extra: Tint;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let uv = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(uv * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4f {
    return tint.color * extra.color;
}
"#;

/// A renderer that binds its uniform by name follows a reload that
/// renumbers it: the reload is accepted with a new layout generation,
/// the bind group built for the old layout no longer validates, and one
/// rebuilt for the new layout draws the same color. A reload that adds a
/// binding the renderer does not bind is refused, naming it.
#[test]
fn a_renderer_binding_by_name_follows_a_renumbered_binding() {
    let assets = TestAssets::engine().copied();
    let path = assets.engine_root().join("named_probe.wgsl");
    std::fs::write(&path, shader_source("1.0")).expect("the shader is writable");
    let context = assets.registries();
    let context = context;
    let shader = context
        .assets()
        .load::<Shader>("named_probe")
        .expect("the shader loads");
    let tint = uniform(&context, [0.0, 1.0, 0.0, 1.0]);
    let target = Target::new(context.render_context().device());
    let bind = |shader: &Shader| {
        shader
            .create_bind_group(0, None, &[("tint", tint.as_entire_binding())])
            .expect("the tint binds")
    };
    let before = bind(&shader.read());
    let generation = shader.read().layout_generation();
    assert_eq!(
        draw(&context, &shader.read(), &[&before], &target).expect("a valid frame"),
        [0, 255, 0, 255]
    );

    write_and_reload(&context, &path, RENUMBERED);
    assert!(reload_error_messages(&context).is_empty());
    assert!(shader.read().source.contains("@binding(1)"));
    assert_ne!(shader.read().layout_generation(), generation);
    assert!(
        draw(&context, &shader.read(), &[&before], &target).is_err(),
        "the bind group of the old layout no longer validates"
    );
    let after = bind(&shader.read());
    assert_eq!(
        draw(&context, &shader.read(), &[&after], &target).expect("a valid frame"),
        [0, 255, 0, 255]
    );

    // A larger uniform than the renderer's buffer is not bound at all,
    // rather than failing when it draws.
    write_and_reload(
        &context,
        &path,
        &RENUMBERED.replace("color: vec4f }", "color: vec4f, scale: vec4f }"),
    );
    assert!(reload_error_messages(&context).is_empty());
    assert!(shader
        .read()
        .create_bind_group(0, None, &[("tint", tint.as_entire_binding())])
        .is_none());

    // A version that no longer binds the tint at all is refused: the
    // renderer would skip its draws.
    write_and_reload(
        &context,
        &path,
        &shader_source("1.0")
            .replace("return tint.color * 1.0;", "return vec4f(1.0);")
            .replace("@group(0) @binding(0) var<uniform> tint: Tint;", ""),
    );
    let errors = reload_error_messages(&context);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].contains("group 0 no longer declares"),
        "{errors:?}"
    );

    write_and_reload(&context, &path, UNKNOWN_BINDING);
    let errors = reload_error_messages(&context);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].contains("group 0 binding 1 `extra`"),
        "{errors:?}"
    );
    assert!(shader.read().source.contains("tinted"));
}

/// A reload that keeps every binding keeps the layout generation, so
/// bind groups built before it stay valid.
#[test]
fn a_reload_that_keeps_the_layout_keeps_its_generation() {
    let assets = TestAssets::engine().copied();
    let path = assets.engine_root().join("kept_probe.wgsl");
    std::fs::write(&path, shader_source("1.0")).expect("the shader is writable");
    let context = assets.registries();
    let context = context;
    let shader = context
        .assets()
        .load::<Shader>("kept_probe")
        .expect("the shader loads");
    let generation = shader.read().layout_generation();
    write_and_reload(&context, &path, &shader_source("0.5"));
    assert!(shader.read().source.contains("0.5"));
    assert_eq!(shader.read().layout_generation(), generation);
}

/// A reload that only reorders an enum keeps the bind-group layout, and the
/// material still reads its blend mode by the new order.
#[test]
fn a_material_follows_a_reload_that_changes_an_enum() {
    use crate::assets::material::{Material, MaterialBlendMode};

    let assets = TestAssets::engine().copied();
    let path = assets.engine_root().join("enum_probe.wgsl");
    let source = |variants: &str| {
        let extra = "@group(3) @binding(1) var<uniform> mode: Mode;";
        let shader = material_shader(extra, "");
        format!("//#enum Mode: blend_mode {{ {variants} }}\n{shader}")
    };
    std::fs::write(&path, source("Opaque, Alpha")).expect("the shader is writable");
    let context = assets.registries();
    let shader = context
        .assets()
        .load::<Shader>("enum_probe")
        .expect("the shader loads");
    let mut material = Material::from_shader(&context, shader);
    assert_eq!(material.blend_mode(), MaterialBlendMode::Opaque);

    write_and_reload(&context, &path, &source("Alpha, Opaque"));
    material.follow_shader(&context);
    assert_eq!(material.blend_mode(), MaterialBlendMode::Alpha);
}

/// A pass's shader whose group 2 binds the materials of a material
/// shader's group 3, as the G-buffer and masked shadow shaders do.
/// `extra` is spliced into group 2 and `color` is its fragment color.
fn pass_shader(extra: &str, color: &str) -> String {
    format!(
        r#"
struct Tint {{ color: vec4f }}
@group(0) @binding(0) var<uniform> u0: Tint;
@group(1) @binding(0) var<uniform> u1: Tint;

struct MaterialProperties {{ base_color: vec4f }}
@group(2) @binding(0) var<uniform> material: MaterialProperties;
{extra}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {{
    let uv = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(uv * 2.0 - 1.0, 0.0, 1.0);
}}

@fragment
fn fs_main() -> @location(0) vec4f {{
    return u0.color * u1.color * material.base_color * {color};
}}
"#
    )
}

/// Once a pass's group 2 is found to share a material group, a reload
/// of the pass that keeps its bindings is accepted, and so is one that
/// adds a binding a material fills, which then no longer matches the
/// material shader until it follows.
#[test]
fn a_pass_sharing_a_material_group_follows_its_reloads() {
    let assets = TestAssets::engine().copied();
    let material_path = assets.engine_root().join("shared_material_probe.wgsl");
    std::fs::write(&material_path, material_shader("", "")).expect("the shader is writable");
    let path = assets.engine_root().join("pass_probe.wgsl");
    std::fs::write(&path, pass_shader("", "1.0")).expect("the shader is writable");
    let context = assets.registries();
    let context = context;
    let registry = context.assets();
    let material = registry
        .load::<Shader>("shared_material_probe")
        .expect("the material shader loads");
    let pass = registry
        .load::<Shader>("pass_probe")
        .expect("the pass loads");
    assert!(pass.read().shares_material_group(2, &material.read(), 3));

    // A material uniform of another size, with the same entries, is a
    // buffer the pass's group cannot bind.
    write_and_reload(
        &context,
        &material_path,
        &material_shader("", "").replace("base_color: vec4f }", "base_color: vec4f, gain: vec4f }"),
    );
    assert!(reload_error_messages(&context).is_empty());
    assert!(!pass.read().shares_material_group(2, &material.read(), 3));
    // Nor is one whose bindings keep their kinds and sizes under other
    // variables.
    write_and_reload(
        &context,
        &material_path,
        &material_shader("", "")
            .replace("var<uniform> material:", "var<uniform> props:")
            .replace("* material.base_color", "* props.base_color"),
    );
    assert!(reload_error_messages(&context).is_empty());
    assert!(!pass.read().shares_material_group(2, &material.read(), 3));
    write_and_reload(&context, &material_path, &material_shader("", ""));
    assert!(pass.read().shares_material_group(2, &material.read(), 3));

    write_and_reload(&context, &path, &pass_shader("", "0.5"));
    assert!(reload_error_messages(&context).is_empty());
    assert!(pass.read().source.contains("0.5"));

    // A group the pass does not bind materials to stays its renderer's:
    // the G-buffer renderer binds nothing at group 3.
    write_and_reload(
        &context,
        &path,
        &pass_shader(
            "@group(3) @binding(0) var<uniform> extra: Tint;",
            "extra.color",
        ),
    );
    let errors = reload_error_messages(&context);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].contains("group 3 binding 0 `extra` was added"),
        "{errors:?}"
    );

    let texture = "@group(2) @binding(1) var tint_texture: texture_2d<f32>;\n\
                       @group(2) @binding(2) var tint_sampler: sampler;";
    write_and_reload(
        &context,
        &path,
        &pass_shader(
            texture,
            "textureSample(tint_texture, tint_sampler, vec2f(0.5))",
        ),
    );
    assert!(reload_error_messages(&context).is_empty());
    assert!(!pass.read().shares_material_group(2, &material.read(), 3));
}
