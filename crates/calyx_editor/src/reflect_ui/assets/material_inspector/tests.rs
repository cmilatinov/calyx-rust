use super::*;
use crate::reflect_ui::test_harness::{any_changed, InspectorHarness};
use crate::reflect_ui::type_inspector::InspectorContext;
use calyx_engine::assets::AssetRef;
use calyx_engine::ui::UiPoint;
use egui_wgpu::wgpu;
use std::path::PathBuf;

/// The id of the shown variable.
const VARIABLE: &str = "/3.2.64";

fn variable(type_name: Option<&str>, value: ShaderVariableValue) -> ShaderVariable {
    ShaderVariable {
        group: 3,
        binding: 2,
        offset: Some(64),
        name: "blend_mode".into(),
        span: Some(4),
        type_name: type_name.map(str::to_owned),
        value,
    }
}

fn blend_mode() -> ShaderEnum {
    ShaderEnum {
        name: "BlendMode".into(),
        host_enum: Some("blend_mode".into()),
        variants: vec!["Opaque".into(), "Alpha".into()],
        file: PathBuf::from("blend_mode.wgsl"),
        line: 1,
    }
}

/// Shows `variable` of a shader with the enum [`blend_mode`].
fn show(variable: &mut ShaderVariable) -> impl FnMut(&mut InspectorUi, &InspectorContext) + '_ {
    let enums = [blend_mode()];
    move |ui, ctx| MaterialInspector::show_variable(ui, ctx.assets.assets(), &enums, variable)
}

#[test]
fn a_variable_of_an_enum_is_picked_from_its_variants() {
    let mut h = InspectorHarness::new();
    let mut variable = variable(Some("BlendMode"), ShaderVariableValue::Uint(0));
    h.idle(3, &mut show(&mut variable));
    assert!(any_changed(&h.pick(
        VARIABLE,
        "1",
        &mut show(&mut variable)
    )));
    assert_eq!(h.text_of(VARIABLE), "Alpha");
    assert!(matches!(variable.value, ShaderVariableValue::Uint(1)));
}

#[test]
fn an_enum_shows_a_number_that_is_none_of_its_variants() {
    let mut h = InspectorHarness::new();
    let mut variable = variable(Some("BlendMode"), ShaderVariableValue::Uint(9));
    h.idle(3, &mut show(&mut variable));
    assert_eq!(h.text_of(VARIABLE), "9");
}

#[test]
fn a_plain_integer_is_dragged() {
    let mut h = InspectorHarness::new();
    let mut variable = variable(None, ShaderVariableValue::Uint(7));
    h.idle(3, &mut show(&mut variable));
    h.drag(VARIABLE, (20.0, 0.0), &mut show(&mut variable));
    let ShaderVariableValue::Uint(value) = variable.value else {
        panic!("it should still be an integer");
    };
    assert!(value > 7);
}

#[test]
fn a_vector_keeps_its_other_parts() {
    let mut h = InspectorHarness::new();
    let mut variable = variable(None, ShaderVariableValue::Vec3([1.0, 2.0, 3.0]));
    h.idle(3, &mut show(&mut variable));
    h.drag(
        &format!("{VARIABLE}-y"),
        (20.0, 0.0),
        &mut show(&mut variable),
    );
    let ShaderVariableValue::Vec3([x, y, z]) = variable.value else {
        panic!("it should still be a vector");
    };
    assert_eq!((x, z), (1.0, 3.0));
    assert!(y > 2.0);
}

#[test]
fn a_texture_is_a_color_or_an_asset() {
    let mut h = InspectorHarness::new();
    let texture = MaterialTexture::Color([0.5; 4]);
    let mut variable = variable(None, ShaderVariableValue::Texture2D(texture));
    h.idle(3, &mut show(&mut variable));
    assert!(h.shows(&format!("{VARIABLE}/color")));

    let source = format!("{VARIABLE}/source");
    h.pick(&source, "1", &mut show(&mut variable));
    let asset = MaterialTexture::Asset(AssetRef::default());
    assert!(matches!(&variable.value, ShaderVariableValue::Texture2D(it) if *it == asset));
    assert!(h.shows(&format!("{VARIABLE}/asset")));

    h.pick(&source, "0", &mut show(&mut variable));
    let white = MaterialTexture::Color([1.0; 4]);
    assert!(matches!(&variable.value, ShaderVariableValue::Texture2D(it) if *it == white));
}

/// Every new color makes a texture, so that a drag gives the material only its last one.
#[test]
fn the_color_of_a_texture_changes_when_a_drag_ends() {
    let mut h = InspectorHarness::new();
    let texture = MaterialTexture::Color([1.0; 4]);
    let mut variable = variable(None, ShaderVariableValue::Texture2D(texture));
    let color = format!("{VARIABLE}/color");
    h.idle(3, &mut show(&mut variable));
    h.click(&color, &mut show(&mut variable));

    let mut seen = Vec::new();
    let picker = h.rect(&format!("{color}:picker"));
    let start = UiPoint::new(picker.min.x + 40.0, picker.min.y + 40.0);
    let offsets = [(20.0, 10.0), (40.0, 20.0), (60.0, 30.0)];
    h.drag_through(start, &offsets, &mut |ui, ctx| {
        show(&mut variable)(ui, ctx);
        if let ShaderVariableValue::Texture2D(MaterialTexture::Color(color)) = variable.value {
            seen.push(color);
        }
    });
    seen.dedup();
    assert_eq!(
        seen.len(),
        2,
        "it went from {:?} to {:?}",
        seen.first(),
        seen
    );
}

#[test]
fn colors_come_back_as_they_went() {
    for color in [
        [0.0, 0.0, 0.0, 1.0],
        [1.0, 1.0, 1.0, 0.0],
        [1.0, 0.0, 1.0, 1.0],
    ] {
        assert_eq!(from_ui(to_ui(color)), color);
    }
    // The picker gets back each color it reported, at any alpha.
    for byte in 0..=u8::MAX {
        let color = UiColor::rgba(byte, 90, 31, 255 - byte);
        assert_eq!(to_ui(from_ui(color)), color);
    }
}

/// A texture of the kind that `describe` makes of a plain one, seen through `dimension`,
/// without a file.
fn is_plain(
    dimension: wgpu::TextureViewDimension,
    describe: impl FnOnce(&mut wgpu::TextureDescriptor),
) -> bool {
    let h = InspectorHarness::new();
    let mut description = wgpu::TextureDescriptor {
        label: Some("test_texture"),
        size: wgpu::Extent3d {
            width: 16,
            height: 16,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    };
    describe(&mut description);
    let view = wgpu::TextureViewDescriptor {
        dimension: Some(dimension),
        ..Default::default()
    };
    let context = h.registries.render_context().clone();
    let texture = Texture::new(context, &description, None, Some(view));
    let assets = h.registries.assets();
    let texture = assets.create("test_texture".into(), texture).unwrap();
    let meta = assets.asset_meta_from_id(texture.id()).unwrap();
    is_texture_2d(assets, &meta)
}

#[test]
fn a_material_is_offered_only_plain_2d_textures() {
    use wgpu::TextureViewDimension::{Cube, D2};
    assert!(is_plain(D2, |_| {}));
    assert!(!is_plain(Cube, |it| it.size.depth_or_array_layers = 6));
    assert!(!is_plain(D2, |it| {
        it.sample_count = 4;
        it.usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
    }));
}
