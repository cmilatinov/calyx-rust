//! Enums: `//#enum` declarations, replaced by the alias and constants they
//! declare.

use crate::{Segment, ShaderError, SourceFile};
use regex::Regex;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::OnceLock;

/// An enum a `//#enum` line declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderEnum {
    /// The name of its WGSL type, an alias of `u32`.
    pub name: String,
    /// The enum of the host the declaration names, when it names one.
    pub host_enum: Option<String>,
    /// Its variants as written. The value of each is its index.
    pub variants: Vec<String>,
    /// The file that declares it.
    pub file: PathBuf,
    /// The line of its `//#enum`, from 1.
    pub line: usize,
}

impl ShaderEnum {
    /// The enum `line` declares, without its location, or `None` when it is
    /// not a well-formed `//#enum` line.
    fn parse(line: &str) -> Option<Self> {
        let captures = enum_regex().captures(line)?;
        let variants = captures[3].trim();
        let variants: Vec<String> = variants
            .strip_suffix(',')
            .unwrap_or(variants)
            .split(',')
            .map(|variant| variant.trim().to_owned())
            .collect();
        let mut names = HashSet::new();
        variants
            .iter()
            .all(|variant| is_identifier(variant) && names.insert(screaming_snake(variant)))
            .then(|| Self {
                name: captures[1].to_owned(),
                host_enum: captures.get(2).map(|name| name.as_str().to_owned()),
                variants,
                file: PathBuf::new(),
                line: 0,
            })
    }

    /// The WGSL the declaration stands for, on one line so the source map
    /// holds.
    fn to_wgsl(&self) -> String {
        let name = &self.name;
        let prefix = screaming_snake(name);
        let mut wgsl = format!("alias {name} = u32;");
        for (value, variant) in self.variants.iter().enumerate() {
            let variant = screaming_snake(variant);
            wgsl.push_str(&format!(" const {prefix}_{variant}: {name} = {value}u;"));
        }
        wgsl
    }
}

fn enum_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(
            r"^\s*//#enum\s+([A-Za-z_][A-Za-z0-9_]*)\s*(?::\s*([A-Za-z_][A-Za-z0-9_]*)\s*)?\{([^{}]*)\}\s*$",
        )
        .expect("the enum regex compiles")
    })
}

fn is_identifier(text: &str) -> bool {
    text.starts_with(|c: char| c == '_' || c.is_ascii_alphabetic())
        && text.chars().all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// `name`, a Rust-style type or variant name, as a constant's:
/// `BlendMode` becomes `BLEND_MODE`.
fn screaming_snake(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut constant = String::new();
    for (index, char) in chars.iter().enumerate() {
        let previous = index.checked_sub(1).map(|index| chars[index]);
        let starts_word = char.is_ascii_uppercase()
            && previous.is_some_and(|previous| {
                previous.is_ascii_lowercase()
                    || previous.is_ascii_digit()
                    || (previous.is_ascii_uppercase()
                        && chars.get(index + 1).is_some_and(char::is_ascii_lowercase))
            });
        if starts_word {
            constant.push('_');
        }
        constant.push(char.to_ascii_uppercase());
    }
    constant
}

/// Replaces each `//#enum` line of `segments` by the WGSL it stands for, and
/// returns the enums declared, in order.
pub(crate) fn expand(
    files: &[SourceFile],
    segments: &mut [Segment],
) -> Result<Vec<ShaderEnum>, ShaderError> {
    let mut enums = Vec::new();
    for segment in segments {
        if !segment.text.contains("//#enum") {
            continue;
        }
        let mut text = String::with_capacity(segment.text.len());
        for (index, line) in segment.text.split_inclusive('\n').enumerate() {
            let code = line.trim_end_matches(['\r', '\n']);
            if !code.trim_start().starts_with("//#enum") {
                text.push_str(line);
                continue;
            }
            let file = files[segment.file].path.clone();
            let number = segment.first_line + index;
            let Some(declared) = ShaderEnum::parse(code) else {
                return Err(ShaderError::MalformedEnum {
                    file,
                    line: number,
                    text: code.trim().to_owned(),
                });
            };
            text.push_str(&declared.to_wgsl());
            text.push_str(&line[code.len()..]);
            enums.push(ShaderEnum {
                file,
                line: number,
                ..declared
            });
        }
        segment.text = text;
    }
    Ok(enums)
}

#[cfg(test)]
mod tests;
