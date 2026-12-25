use super::*;
use crate::render::shader::test_probe::{
    draw, material_shader, reload_error_messages, uniform, write_and_reload, Target,
};

/// A reload that adds a texture and its sampler to a material's group is
/// accepted; the material gains the new inputs with their defaults,
/// keeps its color, and its rebuilt bind group draws a valid frame. A
/// storage buffer, which a material cannot fill, is refused, naming it.
#[test]
fn a_material_follows_a_reload_that_adds_an_optional_binding() {
    let assets = TestAssets::engine().copied();
    let path = assets.engine_root().join("material_probe.wgsl");
    std::fs::write(&path, material_shader("", "")).expect("the shader is writable");
    let context = assets.registries();
    let context = context;
    let registry = context.assets();
    let shader = registry
        .load::<Shader>("material_probe")
        .expect("the shader loads");
    let default_texture = registry.white_texture().expect("the white texture");
    let material = AssetHandle::new(Material::from_shader(&context, shader.clone()));
    let material_id = material.id();
    assert!(material.write().set_variable(
        "base_color",
        ShaderVariableValue::Color([0.0, 0.0, 1.0, 1.0])
    ));
    let white = uniform(&context, [1.0; 4]);
    let target = Target::new(context.render_context().device());
    // One cache across the reloads, as a view keeps it from frame to frame.
    let mut cache = MaterialCache::default();
    let mut draw_material = || {
        material.write().follow_shader(&context);
        let mut state = AssetRenderState::default();
        state.materials.insert(material_id, material.clone());
        state.shaders.insert(shader.id(), shader.clone());
        material
            .read()
            .collect_textures(&context, &mut state.textures, default_texture.clone());
        let meshes = MeshCache::default();
        let locked = state.lock(&meshes);
        let render_context = context.render_context();
        let groups = cache
            .prepare(
                render_context.device(),
                render_context.queue(),
                &context,
                default_texture.clone(),
                &locked,
            )
            .remove(&material_id)
            .unwrap_or_default();
        let shader = shader.read();
        let renderer_groups = ["u0", "u1", "u2"]
            .iter()
            .enumerate()
            .map(|(group, name)| {
                shader
                    .create_bind_group(group as u32, None, &[(name, white.as_entire_binding())])
                    .expect("the uniform binds")
            })
            .collect::<Vec<_>>();
        let material_group = groups.get(&3).expect("the material binds group 3");
        draw(
            &context,
            &shader,
            &[
                &renderer_groups[0],
                &renderer_groups[1],
                &renderer_groups[2],
                material_group,
            ],
            &target,
        )
    };
    assert_eq!(draw_material().expect("a valid frame"), [0, 0, 255, 255]);

    let texture = "@group(3) @binding(1) var tint_texture: texture_2d<f32>;\n\
                       @group(3) @binding(2) var tint_sampler: sampler;";
    write_and_reload(
        &context,
        &path,
        &material_shader(
            texture,
            " * textureSample(tint_texture, tint_sampler, vec2f(0.5))",
        ),
    );
    assert!(reload_error_messages(&context).is_empty());
    assert!(shader.read().source.contains("tint_texture"));
    assert_eq!(
        draw_material().expect("a valid frame"),
        [0, 0, 255, 255],
        "the new texture defaults to white and the color is kept"
    );
    assert!(material
        .read()
        .variables
        .iter()
        .any(|variable| variable.name == "tint_texture"));

    // A renumbered texture keeps the value set on it, by its name.
    assert!(material.write().set_variable(
        "tint_texture",
        ShaderVariableValue::Texture2D(MaterialTexture::Color([0.0, 0.0, 0.5, 1.0])),
    ));
    assert_eq!(draw_material().expect("a valid frame"), [0, 0, 128, 255]);
    let renumbered = "@group(3) @binding(3) var tint_sampler: sampler;\n\
                          @group(3) @binding(4) var tint_texture: texture_2d<f32>;";
    write_and_reload(
        &context,
        &path,
        &material_shader(
            renumbered,
            " * textureSample(tint_texture, tint_sampler, vec2f(0.5))",
        ),
    );
    assert!(reload_error_messages(&context).is_empty());
    assert_eq!(
        draw_material().expect("a valid frame"),
        [0, 0, 128, 255],
        "the texture keeps its value at its new binding"
    );

    // A lone scalar uniform gets a buffer of its own size, which a
    // unit multiplier fills with one.
    write_and_reload(
        &context,
        &path,
        &material_shader(
            "@group(3) @binding(1) var<uniform> normal_scale: f32;",
            " * normal_scale",
        ),
    );
    assert!(reload_error_messages(&context).is_empty());
    assert_eq!(draw_material().expect("a valid frame"), [0, 0, 255, 255]);

    // A nested struct's members are written at their own offsets: the
    // inner scale multiplies and the outer offset, zero, adds nothing.
    write_and_reload(
        &context,
        &path,
        &material_shader(
            "struct Inner { scale: vec4f }
                 struct Outer { bias: vec4f, inner: Inner }
                 @group(3) @binding(1) var<uniform> extra: Outer;",
            " * extra.inner.scale + extra.bias",
        ),
    );
    assert!(reload_error_messages(&context).is_empty());
    // The material takes the new variables as it draws its first frame.
    draw_material().expect("a valid frame");
    assert!(material
        .write()
        .set_variable("scale", ShaderVariableValue::Vec4([1.0; 4])));
    assert_eq!(draw_material().expect("a valid frame"), [0, 0, 255, 255]);

    // A uniform whose entry stays the same but whose type no variable
    // reflects is refused too: the material would drop its buffer.
    write_and_reload(
        &context,
        &path,
        &material_shader(
            "struct Flags { flags: vec4u }
                 @group(3) @binding(1) var<uniform> extra: Flags;",
            " * vec4f(extra.flags)",
        ),
    );
    let errors = reload_error_messages(&context);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].contains("group 3 binding 1 `extra`"),
        "{errors:?}"
    );

    // Dropping the whole material group is refused: the passes that
    // bind it would skip every batch.
    write_and_reload(
        &context,
        &path,
        &material_shader("", "")
            .replace(
                "@group(3) @binding(0) var<uniform> material: MaterialProperties;",
                "",
            )
            .replace(" * material.base_color", ""),
    );
    let errors = reload_error_messages(&context);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].contains("group 3 no longer declares"),
        "{errors:?}"
    );

    // A storage buffer, and a uniform array no variable reflects, are
    // bindings a material cannot fill.
    for binding in [
        "@group(3) @binding(1) var<storage, read> weights: array<f32>;",
        "@group(3) @binding(1) var<uniform> weights: array<vec4f, 2>;",
    ] {
        write_and_reload(
            &context,
            &path,
            &material_shader(binding, " * vec4f(weights[0])"),
        );
        let errors = reload_error_messages(&context);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(
            errors[0].contains("group 3 binding 1 `weights`"),
            "{errors:?}"
        );
        assert!(errors[0].contains("material cannot fill"), "{errors:?}");
    }
}
