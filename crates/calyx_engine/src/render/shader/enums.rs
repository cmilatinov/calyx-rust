//! Checks a shader's `//#enum` declarations against the engine's enums.

use crate::assets::material::{Material, MaterialBlendMode};
use calyx_shader::ShaderEnum;

/// Why the engine cannot use `enums`, the enums the shader of `module`
/// declares, or `Ok` when it can: each host enum they name is one of the
/// engine's with every variant they list, and a material has one blend mode.
pub(super) fn check(enums: &[ShaderEnum], module: &naga::Module) -> Result<(), String> {
    for declared in enums {
        let Some(host_enum) = &declared.host_enum else {
            continue;
        };
        let place = format!("{}:{}", declared.file.display(), declared.line);
        let name = &declared.name;
        if host_enum != MaterialBlendMode::SHADER_NAME {
            return Err(format!(
                "{place}: enum `{name}` stands for `{host_enum}`, which the engine does not have; \
                 it has `{}`",
                MaterialBlendMode::SHADER_NAME
            ));
        }
        if let Some(variant) = declared
            .variants
            .iter()
            .find(|variant| MaterialBlendMode::from_name(variant).is_none())
        {
            return Err(format!(
                "{place}: `{variant}` of enum `{name}` is no `{host_enum}` of the engine; \
                 it has {:?}",
                MaterialBlendMode::ALL
            ));
        }
        let fields: Vec<String> = Material::reflect_variables(module)
            .into_iter()
            .filter(|variable| variable.type_name.as_ref() == Some(name))
            .map(|variable| variable.name)
            .collect();
        if fields.len() > 1 {
            return Err(format!(
                "{place}: a material has one `{host_enum}`, but {} are of enum `{name}`",
                fields.join(", ")
            ));
        }
    }
    Ok(())
}

/// Whether two versions of a shader declare the same enums, wherever they
/// declare them.
pub(super) fn same(left: &[ShaderEnum], right: &[ShaderEnum]) -> bool {
    let declared = |enums: &[ShaderEnum]| -> Vec<(String, Option<String>, Vec<String>)> {
        enums
            .iter()
            .map(|e| (e.name.clone(), e.host_enum.clone(), e.variants.clone()))
            .collect()
    };
    declared(left) == declared(right)
}

#[cfg(test)]
mod tests;
