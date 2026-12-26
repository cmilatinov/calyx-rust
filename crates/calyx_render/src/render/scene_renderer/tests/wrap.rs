//! What a material shows of an image where its mesh has texture coordinates
//! outside 0 to 1.

use std::collections::HashSet;

use super::*;
use crate::assets::{AssetFiles, AssetRegistry, AssetSelection};

/// A square across the view, seen from both sides, whose texture coordinates go
/// from 0 to 2.
const SQUARE: &str = "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\n\
                      vt 0 0\nvt 2 0\nvt 2 2\nvt 0 2\nvn 0 0 -1\n\
                      f 1/1/1 2/2/1 3/3/1 4/4/1\nf 4/4/1 3/3/1 2/2/1 1/1/1\n";

/// An image with another color in each quarter.
fn quarters() -> image::RgbaImage {
    image::RgbaImage::from_fn(64, 64, |x, y| {
        image::Rgba(match (x < 32, y < 32) {
            (true, true) => [255, 0, 0, 255],
            (false, true) => [0, 255, 0, 255],
            (true, false) => [0, 0, 255, 255],
            (false, false) => [255, 255, 255, 255],
        })
    })
}

/// The square with the image in its material, and the renderer that draws it.
struct Square {
    context: Registries,
    renderer: SceneRenderer,
    scene: Scene,
}

impl Square {
    const SIZE: (u32, u32) = (128, 128);

    fn new(context: Registries) -> Self {
        let assets = context.assets();
        let texture = assets.asset_id("quarters").expect("the image is an asset");
        let texture = MaterialTexture::Asset(AssetRef::from_id(texture));
        let material = emissive_material(&context, "test/quarters", texture);
        let mesh = assets.load::<Mesh>("square").expect("the mesh loads");
        let mut builder = SceneBuilder::new(context.clone());
        spawn_mesh(&mut builder, "square", &mesh, &material, Vec3::zeros());
        Self {
            renderer: renderer(&context, 1, Self::SIZE),
            scene: builder.finish(),
            context,
        }
    }

    /// Whether the image shows again right of, above and beside itself, from what
    /// the middles of its quarters show there.
    fn tiles(&mut self) -> bool {
        let (camera, transform) = front_camera(1.0, 2.0);
        let camera = camera.with_clear_color(Color::BLACK);
        let view = SceneView::new(&camera, &transform);
        self.renderer
            .render_scene_base(&view, &self.scene, None, None);
        self.renderer.finalize_scene();
        let image = read_scene_texture(&self.renderer, self.context.render_context());
        let tile = |x: f32, y: f32| {
            [(0.0, 0.0), (0.5, 0.0), (0.0, 0.5), (0.5, 0.5)].map(|(u, v)| {
                let position = vec3(x + u - 0.75, y + v - 0.75, 0.0);
                let (x, y) = project(&camera, &transform, position, Self::SIZE);
                image.get_pixel(x, y).0
            })
        };
        let tiles = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(x, y)| tile(x, y));
        let colors = |tile: [[u8; 4]; 4]| tile.into_iter().collect::<HashSet<_>>().len();
        assert!(tiles.iter().any(|tile| colors(*tile) == 4), "{tiles:?}");
        tiles.iter().all(|tile| *tile == tiles[0])
    }
}

#[test]
fn an_image_in_a_material_repeats_when_it_is_set_to_and_clamps_otherwise() {
    let assets = TestAssets::engine().copied();
    let project = assets.engine_root().with_file_name("project");
    std::fs::create_dir(&project).unwrap();
    std::fs::write(project.join("square.obj"), SQUARE).unwrap();
    quarters().save(project.join("quarters.png")).unwrap();
    let context = assets.registries_for_project(&project);
    let registry = context.assets();
    let id = registry.asset_id("quarters").unwrap();
    let mut square = Square::new(context.clone());
    assert!(!square.tiles(), "an image clamps by default");

    // The renderer that is open shows each change in its next frame.
    registry.set_texture_repeat(id, false).unwrap();
    assert!(!square.tiles());
    registry.set_texture_repeat(id, true).unwrap();
    assert!(square.tiles(), "the open renderer shows the change");
    assert!(
        Square::new(assets.registries_for_project(&project)).tiles(),
        "the setting is there when the assets open again"
    );

    let path = assets.engine_root().with_file_name("game.cxassets");
    let selection = AssetSelection::default();
    registry.write_archive(&path, &selection, None).unwrap();
    let files = AssetFiles::packaged(&path, None, None).unwrap();
    let types = Registries::host_types();
    let archive = AssetRegistry::new(files, context.render_context().clone(), types).unwrap();
    assert!(
        Square::new(archive.registries()).tiles(),
        "the setting is in a package"
    );

    registry.set_texture_repeat(id, false).unwrap();
    assert!(!square.tiles(), "it clamps again");
}
