use super::*;
use crate::assets::{Asset, AssetHandle};
use crate::component::ComponentMesh;
use crate::scene::Prefab;
use crate::test_support::TestAssets;
use crate::utils::TypeUuid;

fn node(name: &str, meshes: Vec<usize>, transform: Mat4) -> ImportedNode {
    ImportedNode {
        name: name.to_string(),
        transform,
        meshes,
        children: Vec::new(),
        only_lods: false,
    }
}

fn triangle(name: &str) -> ImportedMesh {
    ImportedMesh {
        name: name.to_string(),
        positions: vec![Vec3::zeros(), Vec3::x(), Vec3::y()],
        normals: vec![Vec3::z(); 3],
        tangents: vec![Vec3::x().push(1.0); 3],
        indices: vec![0, 1, 2],
        uvs: Vec::new(),
        bones: Vec::new(),
        material: None,
        lods: None,
    }
}

/// A scene that shows each of `meshes` on a node of its own, placed by its transform.
fn scene(meshes: Vec<(ImportedMesh, Mat4)>) -> ImportedScene {
    let mut root = node("RootNode", Vec::new(), Mat4::identity());
    root.children = meshes
        .iter()
        .enumerate()
        .map(|(index, (mesh, transform))| node(&mesh.name, vec![index], *transform))
        .collect();
    ImportedScene {
        meshes: meshes.into_iter().map(|(mesh, _)| mesh).collect(),
        root,
        animations: Vec::new(),
        materials: Vec::new(),
        textures: Vec::new(),
    }
}

/// The names of `scene`'s meshes, each with how many simpler levels it has.
fn levels(scene: &ImportedScene) -> Vec<(&str, usize)> {
    let count = |mesh: &ImportedMesh| mesh.lods.as_ref().map_or(0, |lods| lods.levels.len());
    scene
        .meshes
        .iter()
        .map(|mesh| (mesh.name.as_str(), count(mesh)))
        .collect()
}

#[test]
fn a_model_imports_its_lod_meshes_as_the_levels_of_one_mesh() {
    let assets = TestAssets::models();
    let context = assets.registries();
    let registry = context.assets();
    let path = assets.fixtures_root().join("gltf/Lods.gltf");
    let loaded = Prefab::from_file(&context, &path).unwrap();

    let names: Vec<_> = loaded
        .sub_assets
        .iter()
        .map(|id| registry.asset_meta_from_id(*id).unwrap().display_name)
        .collect();
    assert_eq!(
        names,
        [
            "Rock_LOD0",
            "Rock_LOD0_1",
            "Sign",
            "Post_LOD0",
            "Stone",
            "Moss",
            "Billboard"
        ]
    );
    let mesh = |index: usize| -> AssetHandle<Mesh> {
        registry
            .load_by_id::<Mesh>(loaded.sub_assets[index])
            .unwrap()
    };
    let stone = mesh(0);
    let stone = stone.read();
    let moss = mesh(1);
    let moss = moss.read();
    let triangles = |mesh: &Mesh| {
        let lods = mesh.lods.as_ref().unwrap();
        std::iter::once(mesh)
            .chain(&lods.levels)
            .map(|level| level.indices.len() / 3)
            .collect::<Vec<_>>()
    };
    assert_eq!(triangles(&stone), [2, 1, 1], "Billboard is left out");
    assert_eq!(triangles(&moss), [2, 1, 0], "the last level has no moss");

    // The first simpler level is half the size on a node of twice the scale.
    let lods = stone.lods.as_ref().unwrap();
    assert!(lods.levels[0]
        .vertices
        .iter()
        .all(|vertex| vertex.x.abs() == 1.0 || vertex.x == 0.0));
    assert!(lods.levels[0]
        .normals
        .iter()
        .all(|normal| *normal == Vec3::z()));
    // Both parts measure the whole rock: two quads from y -1 to 3, x -1 to 1.
    for lods in [lods, moss.lods.as_ref().unwrap()] {
        assert_eq!(lods.center, Vec3::y());
        assert!((lods.radius - 5f32.sqrt()).abs() < 1e-6);
    }
    for plain in [2, 3] {
        assert!(mesh(plain).read().lods.is_none());
    }

    let data = &loaded.asset.data;
    let objects = &data.hierarchy[&loaded.asset.root];
    assert_eq!(objects.len(), 3, "the simpler levels have no objects");
    let shown = data
        .components
        .values()
        .filter(|components| components.contains_key(&ComponentMesh::type_uuid()));
    assert_eq!(shown.count(), 4);
}

#[test]
fn levels_go_from_the_lowest_number_up_and_other_names_stay_apart() {
    let place = Mat4::identity();
    let names = [
        "Rock_LOD10",
        "Rock",
        "Rock_LOD2",
        "Rock_LOD3",
        "Rock_LODs",
        "Rock_LOD",
        "Rock_LOD+3",
        "Tree_LOD1",
    ];
    let mut scene = scene(names.map(|name| (triangle(name), place)).into());

    group(&mut scene);

    assert_eq!(
        levels(&scene),
        [
            ("Rock", 0),
            ("Rock_LOD2", 2),
            ("Rock_LODs", 0),
            ("Rock_LOD", 0),
            ("Rock_LOD+3", 0),
            ("Tree_LOD1", 0)
        ]
    );
    let shown = |name: &str| {
        let node = scene.root.children.iter().find(|node| node.name == name);
        let node = node.unwrap();
        (node.meshes.clone(), node.only_lods)
    };
    assert_eq!(shown("Rock_LOD2"), (vec![1], false));
    assert_eq!(shown("Rock_LOD3"), (vec![], true));
    assert_eq!(shown("Tree_LOD1"), (vec![5], false));
}

#[test]
fn skinned_meshes_stay_apart() {
    let skinned = |name: &str| {
        let mut mesh = triangle(name);
        mesh.bones.push(super::super::ImportedBone {
            name: "Hip".into(),
            inverse_bind_transform: Mat4::identity(),
            weights: vec![(0, 1.0)],
        });
        (mesh, Mat4::identity())
    };
    let mut scene = scene(vec![skinned("Body_LOD0"), skinned("Body_LOD1")]);

    group(&mut scene);

    assert_eq!(levels(&scene), [("Body_LOD0", 0), ("Body_LOD1", 0)]);
}

#[test]
fn a_level_on_a_mirrored_node_keeps_facing_the_same_way() {
    let mirror = nalgebra_glm::scaling(&Vec3::new(-2.0, 1.0, 1.0));
    let mut scene = scene(vec![
        (triangle("Rock_LOD0"), Mat4::identity()),
        (triangle("Rock_LOD1"), mirror),
    ]);

    group(&mut scene);

    let level = &scene.meshes[0].lods.as_ref().unwrap().levels[0];
    assert_eq!(level.vertices[1], Vec3::new(-2.0, 0.0, 0.0));
    let [a, b, c] = [0, 1, 2].map(|corner| level.vertices[level.indices[corner] as usize]);
    assert!((b - a).cross(&(c - a)).dot(&level.normals[0]) > 0.0);
    assert_eq!(level.tangents[0], nalgebra_glm::vec4(-1.0, 0.0, 0.0, -1.0));
}

/// Nodes that share mesh data, as linked duplicates in Blender do, share one imported mesh.
#[test]
fn a_level_shown_apart_from_the_detailed_mesh_stays_a_mesh_of_its_own() {
    let at = |x: f32| nalgebra_glm::translation(&Vec3::new(x, 0.0, 0.0));
    let mut scene = scene(vec![
        (triangle("Rock_LOD0"), at(1.0)),
        (triangle("Rock_LOD1"), at(1.0)),
        (triangle("Rock_LOD2"), at(1.0)),
    ]);
    // A second rock with all its levels but the last, and a simple one far away.
    for (name, mesh, x) in [
        ("Rock_LOD0.001", 0, 9.0),
        ("Rock_LOD1.001", 1, 9.0),
        ("FarRock", 1, 50.0),
    ] {
        scene.root.children.push(node(name, vec![mesh], at(x)));
    }

    group(&mut scene);

    assert_eq!(levels(&scene), [("Rock_LOD0", 2), ("Rock_LOD1", 0)]);
    let shown: Vec<_> = scene
        .root
        .children
        .iter()
        .map(|node| (node.name.as_str(), node.meshes.clone(), node.only_lods))
        .collect();
    assert_eq!(
        shown,
        [
            ("Rock_LOD0", vec![0], false),
            ("Rock_LOD1", vec![], true),
            ("Rock_LOD2", vec![], true),
            ("Rock_LOD0.001", vec![0], false),
            ("Rock_LOD1.001", vec![], true),
            ("FarRock", vec![1], false),
        ]
    );
}

/// An FBX can hold two objects of one name under different parents.
#[test]
fn objects_that_share_their_names_each_keep_their_own_levels_in_place() {
    let at = |x: f32| nalgebra_glm::translation(&Vec3::new(x, 0.0, 0.0));
    let mut scene = scene(vec![
        (triangle("Rock_LOD0"), at(0.0)),
        (triangle("Rock_LOD1"), at(0.0)),
        (triangle("Rock_LOD0"), at(9.0)),
        (triangle("Rock_LOD1"), at(9.0)),
    ]);

    group(&mut scene);

    assert_eq!(levels(&scene), [("Rock_LOD0", 1), ("Rock_LOD0", 1)]);
    for mesh in &scene.meshes {
        let level = &mesh.lods.as_ref().unwrap().levels[0];
        assert_eq!(level.vertices, mesh.positions);
    }
}

#[test]
fn a_level_goes_with_the_nearest_copy_of_the_detailed_mesh() {
    let at = |x: f32| nalgebra_glm::translation(&Vec3::new(x, 0.0, 0.0));
    let check = |nodes: &[(&str, usize, f32)], kept: &[(&str, usize)], dropped: &str| {
        let mut scene = scene(Vec::new());
        scene.meshes = vec![triangle("Rock_LOD0"), triangle("Rock_LOD1")];
        for &(name, mesh, x) in nodes {
            scene.root.children.push(node(name, vec![mesh], at(x)));
        }

        group(&mut scene);

        let level = &scene.meshes[0].lods.as_ref().unwrap().levels[0];
        assert_eq!(level.vertices, scene.meshes[0].positions);
        for node in &scene.root.children {
            let name = node.name.as_str();
            let expected = kept.iter().find(|(kept, _)| *kept == name);
            let expected: Vec<usize> = expected.map(|(_, mesh)| *mesh).into_iter().collect();
            assert_eq!(node.meshes, expected, "{name}");
            assert_eq!(node.only_lods, name == dropped, "{name}");
        }
    };
    check(
        &[
            ("FarRock", 1, 50.0),
            ("Rock_LOD0", 0, 1.0),
            ("Rock_LOD1", 1, 1.0),
        ],
        &[("FarRock", 1), ("Rock_LOD0", 0)],
        "Rock_LOD1",
    );
    // The first copy has no simpler level beside it.
    check(
        &[
            ("Rock_LOD0", 0, 0.0),
            ("Rock_LOD0.001", 0, 9.0),
            ("Rock_LOD1", 1, 9.0),
        ],
        &[("Rock_LOD0", 0), ("Rock_LOD0.001", 0)],
        "Rock_LOD1",
    );
}
