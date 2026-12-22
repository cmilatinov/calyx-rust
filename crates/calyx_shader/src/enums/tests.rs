use super::screaming_snake;
use crate::{preprocess, MemoryLoader, Preprocessed, ShaderEnum, ShaderError, SourceLocation};
use std::path::{Path, PathBuf};

/// Preprocesses a shader that includes `module` on its first line.
fn with_module(module: &str) -> Result<Preprocessed, ShaderError> {
    let loader = MemoryLoader::new()
        .with("mode.wgsl", module)
        .with("main.wgsl", "//#include \"mode.wgsl\"\nfn main() {}\n");
    preprocess(&loader, Path::new("main.wgsl"))
}

#[test]
fn an_enum_becomes_an_alias_and_a_constant_per_variant_on_its_line() {
    let module = "// Modes.\r\n//#enum BlendMode: blend_mode { Opaque, AlphaBlend }\r\nfn a() {}\n";
    let shader = with_module(module).expect("the shader preprocesses");
    assert_eq!(
        shader.source,
        "// Modes.\r\n\
         alias BlendMode = u32; \
         const BLEND_MODE_OPAQUE: BlendMode = 0u; \
         const BLEND_MODE_ALPHA_BLEND: BlendMode = 1u;\r\n\
         fn a() {}\n\nfn main() {}\n"
    );
    assert_eq!(
        shader.enums,
        [ShaderEnum {
            name: "BlendMode".into(),
            host_enum: Some("blend_mode".into()),
            variants: vec!["Opaque".into(), "AlphaBlend".into()],
            file: PathBuf::from("mode.wgsl"),
            line: 2,
        }]
    );
    assert_eq!(
        shader.source_map.location(3),
        Some(SourceLocation {
            file: Path::new("mode.wgsl"),
            line: 3
        })
    );
}

#[test]
fn an_enum_may_name_no_host_enum_and_end_with_a_comma() {
    let shader = with_module("  //#enum Side{Left,Right,}\n").expect("the shader preprocesses");
    assert_eq!(shader.enums[0].host_enum, None);
    assert_eq!(shader.enums[0].variants, ["Left", "Right"]);
}

#[test]
fn a_malformed_enum_fails() {
    for line in [
        "//#enum",
        "//#enum Mode",
        "//#enum Mode {}",
        "//#enum Mode { A B }",
        "//#enum Mode { A,, B }",
        "//#enum Mode { 1A }",
        "//#enum Mode: { A }",
        // A variant twice.
        "//#enum Mode { A, B, A }",
        "//#enum Mode { A } // note",
    ] {
        let error = with_module(&format!("\n{line}\n")).expect_err(line);
        assert!(
            matches!(
                &error,
                ShaderError::MalformedEnum { file, line: 2, text }
                    if file == Path::new("mode.wgsl") && text == line
            ),
            "{line}: {error}"
        );
    }
}

#[test]
fn constants_are_named_in_screaming_snake_case() {
    for (name, constant) in [
        ("Opaque", "OPAQUE"),
        ("BlendMode", "BLEND_MODE"),
        ("HDRColor", "HDR_COLOR"),
        ("Uv2Set", "UV2_SET"),
        ("already_snake", "ALREADY_SNAKE"),
    ] {
        assert_eq!(screaming_snake(name), constant);
    }
}
