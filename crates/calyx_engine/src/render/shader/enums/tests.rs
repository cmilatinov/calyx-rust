//! The checks run on a parsed module alone, so these tests need no device.

use super::*;
use calyx_shader::{preprocess, MemoryLoader};
use std::path::Path;

/// What [`check`] says of a shader declaring `declaration` on its first
/// line, whose material uniform has `fields`.
fn check_shader(declaration: &str, fields: &str) -> Result<(), String> {
    let source = format!(
        "{declaration}\nstruct Properties {{ {fields} }}\n\
         @group(3) @binding(0) var<uniform> material: Properties;\n"
    );
    let loader = MemoryLoader::new().with("main.wgsl", source);
    let shader = preprocess(&loader, Path::new("main.wgsl")).expect("the shader preprocesses");
    let module = naga::front::wgsl::parse_str(&shader.source).expect("the shader parses");
    check(&shader.enums, &module)
}

#[test]
fn an_enum_of_the_engines_or_of_none_is_accepted() {
    for (declaration, fields) in [
        (
            "//#enum BlendMode: blend_mode { Opaque, Alpha }",
            "mode: BlendMode",
        ),
        // Fewer variants, in another order and under another name.
        ("//#enum Mix: blend_mode { Alpha }", "mix: Mix, count: u32"),
        ("//#enum Side { Left, Right }", "a: Side, b: Side"),
    ] {
        assert_eq!(check_shader(declaration, fields), Ok(()), "{declaration}");
    }
}

#[test]
fn an_enum_the_engine_cannot_use_is_refused_at_its_line() {
    for (declaration, fields, named) in [
        (
            "//#enum Mode: blend_moed { Opaque }",
            "mode: Mode",
            "blend_moed",
        ),
        (
            "//#enum Mode: blend_mode { Opaque, Add }",
            "mode: Mode",
            "`Add`",
        ),
        (
            "//#enum Mode: blend_mode { Opaque, Alpha }",
            "first: Mode, second: Mode",
            "first, second",
        ),
    ] {
        let error = check_shader(declaration, fields).expect_err(declaration);
        assert!(error.starts_with("main.wgsl:1: "), "{error}");
        assert!(error.contains(named), "{error}");
    }
}
