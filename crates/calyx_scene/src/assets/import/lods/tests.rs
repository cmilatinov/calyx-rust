use super::*;
use crate::assets::{Asset, AssetHandle, FolderSource};
use crate::component::ComponentMesh;
use crate::scene::Prefab;
use crate::test_support::TestAssets;
use crate::utils::TypeUuid;

fn node(name: &str, meshes: Vec<usize>, transform: Mat4) -> ImportedNode {
    ImportedNode {
        name: name.to_string(),
        name_in_file: name.to_string(),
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

fn at(x: f32) -> Mat4 {
    nalgebra_glm::translation(&Vec3::new(x, 0.0, 0.0))
}

fn quarter_turn() -> Mat4 {
    nalgebra_glm::rotation(std::f32::consts::FRAC_PI_2, &Vec3::z())
}

/// Meshes of the fixture with one part of the same material each.
const DETAILED: usize = 4;
const SIMPLE: usize = 2;

/// The scene the glTF importer makes of `nodes`, each a name, a mesh of the fixture and a
/// placement. Nodes with the same mesh share its data, as linked duplicates in Blender do.
fn gltf(nodes: &[(&str, usize, Mat4)]) -> ImportedScene {
    let to_json = |(name, mesh, matrix): &(&str, usize, Mat4)| serde_json::json!({"name": name, "mesh": mesh, "matrix": matrix.as_slice()});
    import_gltf(
        (0..nodes.len()).collect(),
        nodes.iter().map(to_json).collect(),
    )
}

/// The scene the glTF importer makes of groups at the given X, whose children are a name and a
/// mesh of the fixture each.
fn gltf_groups(groups: &[(f32, &[(&str, usize)])]) -> ImportedScene {
    let mut nodes = Vec::new();
    let mut roots = Vec::new();
    for (x, objects) in groups {
        roots.push(nodes.len());
        let children: Vec<_> = (nodes.len() + 1..=nodes.len() + objects.len()).collect();
        nodes.push(
            serde_json::json!({"name": "Group", "translation": [x, 0, 0], "children": children}),
        );
        for (name, mesh) in *objects {
            nodes.push(serde_json::json!({"name": name, "mesh": mesh}));
        }
    }
    import_gltf(roots, nodes)
}

/// Imports the glTF fixture with its nodes replaced.
fn import_gltf(roots: Vec<usize>, nodes: Vec<serde_json::Value>) -> ImportedScene {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/models/gltf/Lods.gltf");
    let mut file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(fixture).unwrap()).unwrap();
    file["scenes"][0]["nodes"] = roots.into();
    file["nodes"] = nodes.into();
    let path = std::env::temp_dir().join(format!("calyx-lods-{}.gltf", uuid::Uuid::new_v4()));
    std::fs::write(&path, file.to_string()).unwrap();
    let scene = super::super::import(&FolderSource, &path);
    std::fs::remove_file(&path).unwrap();
    scene.unwrap()
}

/// Groups `scene`, and checks that it changes nothing.
#[track_caller]
fn check_stays_apart(mut scene: ImportedScene) {
    fn shown(node: &ImportedNode) -> Vec<(Vec<usize>, bool)> {
        let mut all = vec![(node.meshes.clone(), node.only_lods)];
        all.extend(node.children.iter().flat_map(shown));
        all
    }
    let before = shown(&scene.root);
    group(&mut scene);
    assert_eq!(shown(&scene.root), before);
    assert!(scene.meshes.iter().all(|mesh| mesh.lods.is_none()));
}

/// Groups `nodes` as the glTF importer reads them, and checks that the detailed mesh has the
/// simple one as its only level, in the place the simple one has in its own node, and that only
/// the nodes in `dropped` lose their mesh. Returns the names of the meshes that are left.
#[track_caller]
fn check_gltf(nodes: &[(&str, usize, Mat4)], dropped: &[&str]) -> Vec<String> {
    let mut scene = gltf(nodes);
    let shown = |mesh: usize| nodes.iter().position(|node| node.1 == mesh).unwrap();
    let first_mesh =
        |scene: &ImportedScene, node: usize| scene.root.children[node].meshes.first().copied();
    let simple = first_mesh(&scene, shown(SIMPLE)).unwrap();
    let simple = scene.meshes[simple].positions.clone();

    group(&mut scene);

    let detailed = first_mesh(&scene, shown(DETAILED)).expect("the detailed mesh is shown");
    let lods = scene.meshes[detailed].lods.as_ref().expect("levels");
    assert_eq!(lods.levels.len(), 1);
    assert_eq!(lods.levels[0].vertices, simple);
    for (index, (name, mesh, _)) in nodes.iter().enumerate() {
        let is_dropped = dropped.contains(name);
        let node = &scene.root.children[index];
        assert_eq!(node.only_lods, is_dropped, "{name}");
        assert_eq!(node.meshes.len(), usize::from(!is_dropped), "{name}");
        for &shown in &node.meshes {
            assert_eq!(shown == detailed, *mesh == DETAILED, "{name}");
        }
    }
    scene.meshes.into_iter().map(|mesh| mesh.name).collect()
}

#[test]
fn a_level_whose_mesh_another_node_shows_first_still_groups() {
    let meshes = check_gltf(
        &[
            ("FarRock", SIMPLE, at(50.0)),
            ("Rock_LOD0", DETAILED, at(1.0)),
            ("Rock_LOD1", SIMPLE, at(1.0)),
        ],
        &["Rock_LOD1"],
    );
    assert_eq!(meshes, ["FarRock", "Rock_LOD0"], "names stay");

    let meshes = check_gltf(
        &[
            ("Boulder", DETAILED, at(50.0)),
            ("Rock_LOD0", DETAILED, at(1.0)),
            ("Rock_LOD1", SIMPLE, at(1.0)),
        ],
        &["Rock_LOD1"],
    );
    assert_eq!(meshes, ["Boulder"], "names stay");
}

#[test]
fn copies_lose_the_level_they_place_with_the_detailed_mesh_and_others_keep_it() {
    let meshes = check_gltf(
        &[
            ("Rock_LOD0", DETAILED, at(1.0)),
            ("Rock_LOD1", SIMPLE, at(1.0)),
            ("Rock_LOD0.001", DETAILED, at(9.0)),
            ("Rock_LOD1.001", SIMPLE, at(9.0)),
            ("FarRock", SIMPLE, at(50.0)),
        ],
        &["Rock_LOD1", "Rock_LOD1.001"],
    );
    assert_eq!(meshes, ["Rock_LOD0", "Rock_LOD1"]);
}

/// The names decide which node a level belongs to. A copy with another name that fits the level
/// better contradicts them.
#[test]
fn a_level_that_fits_a_copy_with_another_name_better_leaves_the_meshes_apart() {
    for nodes in [
        [
            ("Rock_LOD0", DETAILED, at(0.0)),
            ("Rock_LOD0.001", DETAILED, at(9.0)),
            ("Rock_LOD1", SIMPLE, at(9.0)),
        ],
        [
            ("ArchBack", DETAILED, at(0.0)),
            ("Arch_LOD0", DETAILED, quarter_turn()),
            ("Arch_LOD1", SIMPLE, at(0.0)),
        ],
    ] {
        check_stays_apart(gltf(&nodes));
    }
}

#[test]
fn a_copy_turned_or_mirrored_about_the_same_origin_does_not_turn_the_levels() {
    let mirrored = nalgebra_glm::scaling(&Vec3::new(-1.0, 1.0, 1.0));
    for copy in [quarter_turn(), mirrored] {
        let mut nodes = [
            ("ArchBack", DETAILED, copy),
            ("Arch_LOD0", DETAILED, at(0.0)),
            ("Arch_LOD1", SIMPLE, at(0.0)),
        ];
        check_gltf(&nodes, &["Arch_LOD1"]);
        nodes.rotate_left(1);
        check_gltf(&nodes, &["Arch_LOD1"]);
    }
}

#[test]
fn a_small_offset_far_from_the_origin_moves_the_level() {
    let scale = nalgebra_glm::scaling(&Vec3::repeat(100.0));
    let mut scene = scene(vec![
        (triangle("Rock_LOD0"), at(10_000.0) * scale),
        (triangle("Rock_LOD1"), at(10_005.0) * scale),
    ]);

    group(&mut scene);

    let level = &scene.meshes[0].lods.as_ref().unwrap().levels[0];
    assert!((level.vertices[0] - Vec3::new(0.05, 0.0, 0.0)).norm() < 1e-4);
}

#[test]
fn a_copy_near_the_origin_loses_its_level_when_the_first_pair_is_far_away() {
    // The offset between a pair this far out is off by more than a copy at the origin is large.
    let turned = |angle: f32| nalgebra_glm::rotation(angle, &Vec3::new(1.0, 2.0, 3.0).normalize());
    let far = nalgebra_glm::translation(&Vec3::new(700.3, -431.7, 893.1));
    for step in 1..20 {
        check_gltf(
            &[
                ("Rock_LOD0", DETAILED, far * turned(step as f32 * 0.3)),
                ("Rock_LOD1", SIMPLE, far * turned(step as f32 * 0.3)),
                ("Rock_LOD0.001", DETAILED, turned(0.4)),
                ("Rock_LOD1.001", SIMPLE, turned(0.4)),
            ],
            &["Rock_LOD1", "Rock_LOD1.001"],
        );
    }
}

/// Two levels that name one mesh as each other's must not both vanish, and neither must a mesh
/// that is named as its own level.
#[test]
fn a_detailed_mesh_stays_shown_when_it_is_also_a_level() {
    let mut own_level = gltf(&[
        ("Rock_LOD0", DETAILED, at(1.0)),
        ("Rock_LOD1", DETAILED, at(1.0)),
    ]);
    group(&mut own_level);
    assert!(!own_level.root.children[0].meshes.is_empty());

    let mut each_other = gltf(&[
        ("Pebble_LOD0", SIMPLE, at(1.0)),
        ("Pebble_LOD1", DETAILED, at(1.0)),
        ("Rock_LOD0", DETAILED, at(9.0)),
        ("Rock_LOD1", SIMPLE, at(9.0)),
    ]);
    group(&mut each_other);
    for index in [0, 2] {
        assert!(!each_other.root.children[index].meshes.is_empty());
    }
}

/// A scene of groups of objects, as an FBX can hold objects of one name under different parents.
/// Each object is a name and the X of its placement, and has a mesh of its own.
fn fbx(groups: &[&[(&str, f32)]]) -> ImportedScene {
    let mut scene = scene(Vec::new());
    for objects in groups {
        let mut parent = node("Group", Vec::new(), Mat4::identity());
        for &(name, x) in *objects {
            parent
                .children
                .push(node(name, vec![scene.meshes.len()], at(x)));
            let mut mesh = triangle(name);
            // Tells the meshes apart.
            mesh.positions[1].x = 1.0 + scene.meshes.len() as f32;
            scene.meshes.push(mesh);
        }
        scene.root.children.push(parent);
    }
    scene
}

/// The mesh numbers of the levels of each mesh left in a scene from [`fbx`], after its own.
fn fbx_levels(scene: &ImportedScene) -> Vec<Vec<usize>> {
    let number = |positions: &[Vec3]| (positions[1] - positions[0]).x as usize - 1;
    scene
        .meshes
        .iter()
        .map(|mesh| {
            let levels = mesh.lods.iter().flat_map(|lods| &lods.levels);
            std::iter::once(number(&mesh.positions))
                .chain(levels.map(|level| number(&level.vertices)))
                .collect()
        })
        .collect()
}

#[test]
fn objects_that_share_their_names_each_keep_their_own_levels() {
    let check = |groups: &[&[(&str, f32)]], expected: &[&[usize]]| {
        let mut scene = fbx(groups);
        group(&mut scene);
        assert_eq!(fbx_levels(&scene), expected);
    };
    check(
        &[
            &[("Rock_LOD0", 0.0), ("Rock_LOD1", 0.0)],
            &[("Rock_LOD0", 9.0), ("Rock_LOD1", 9.0)],
        ],
        &[&[0, 1], &[2, 3]],
    );
    // The first object has no simpler level.
    check(
        &[
            &[("Rock_LOD0", 0.0)],
            &[("Rock_LOD0", 9.0), ("Rock_LOD1", 9.0)],
        ],
        &[&[0], &[1, 2]],
    );
    // Every pivot is at the origin, as when an exporter applies the transforms.
    check(
        &[
            &[("Rock_LOD0", 0.0)],
            &[("Rock_LOD0", 0.0), ("Rock_LOD1", 0.0)],
        ],
        &[&[0], &[1, 2]],
    );
}

/// The importer renames the repeats of a name in a glTF, but the names in the file tell the levels.
#[test]
fn repeated_names_in_a_gltf_group_as_the_file_has_them() {
    const OTHER: usize = 5;
    let mut only_second = gltf_groups(&[
        (0.0, &[("Rock_LOD0", DETAILED)]),
        (9.0, &[("Rock_LOD0", OTHER), ("Rock_LOD1", SIMPLE)]),
    ]);
    group(&mut only_second);
    assert_eq!(
        levels(&only_second),
        [("Rock_LOD0", 0), ("Rock_LOD0_3", 1)],
        "the names stay unique"
    );
    let second = &only_second.root.children[1].children;
    assert_eq!(second[0].name, "Rock_LOD0_3");
    assert!(second[1].only_lods);

    let mut both = gltf_groups(&[
        (0.0, &[("Rock_LOD0", DETAILED), ("Rock_LOD1", SIMPLE)]),
        (9.0, &[("Rock_LOD0", OTHER), ("Rock_LOD1", SIMPLE)]),
    ]);
    group(&mut both);
    assert_eq!(levels(&both), [("Rock_LOD0", 1), ("Rock_LOD0_4", 1)]);
}

#[test]
fn a_level_under_a_detailed_object_belongs_to_it() {
    let mut scene = fbx(&[
        &[("Rock_LOD0", 0.0)],
        &[("Rock_LOD0", 0.0), ("Rock_LOD1", 0.0)],
    ]);
    let second = &mut scene.root.children[1].children;
    let level = second.pop().unwrap();
    second[0].children.push(level);

    group(&mut scene);

    assert_eq!(fbx_levels(&scene), [vec![0], vec![1, 2]]);
}

#[test]
fn a_level_apart_from_the_detailed_objects_goes_with_the_one_in_its_place() {
    let mut scene = fbx(&[
        &[("Rock_LOD0", 0.0)],
        &[("Rock_LOD0", 9.0)],
        &[("Rock_LOD1", 9.0)],
    ]);
    group(&mut scene);
    assert_eq!(fbx_levels(&scene), [vec![0], vec![1, 2]]);
}

#[test]
fn unclear_levels_leave_all_meshes_of_the_name_apart() {
    let unclear: [&[&[(&str, f32)]]; 6] = [
        // Two objects are the same level.
        &[
            &[("Rock_LOD0", 0.0), ("Rock_LOD1", 0.0)],
            &[("Rock_LOD1", 9.0)],
        ],
        // The level fits two detailed objects.
        &[
            &[("Rock_LOD0", 0.0)],
            &[("Rock_LOD0", 0.0)],
            &[("Rock_LOD1", 0.0)],
        ],
        // It fits neither.
        &[
            &[("Rock_LOD0", 0.0)],
            &[("Rock_LOD0", 9.0)],
            &[("Rock_LOD1", 8.0)],
        ],
        &[&[("Rock_LOD0", 0.0), ("Rock_LOD0", 9.0), ("Rock_LOD1", 8.0)]],
        // It may be a rock without a detailed object.
        &[&[("Rock_LOD0", 0.0)], &[("Rock_LOD1", 9.0)]],
        // Its group and its place name different detailed objects.
        &[
            &[("Rock_LOD0", 0.0), ("Rock_LOD1", 9.0)],
            &[("Rock_LOD0", 9.0)],
        ],
    ];
    for groups in unclear {
        check_stays_apart(fbx(groups));
    }
}

#[test]
fn a_shared_detailed_mesh_with_different_levels_stays_apart() {
    // Both groups show mesh 0, but each has its own simple mesh.
    let mut own_levels = fbx(&[
        &[("Rock_LOD0", 0.0), ("Rock_LOD1", 0.0)],
        &[("Rock_LOD0", 9.0), ("Rock_LOD1", 9.0)],
    ]);
    own_levels.root.children[1].children[0].meshes = vec![0];
    check_stays_apart(own_levels);

    // Both groups show the same meshes, but place the level differently.
    let mut own_places = fbx(&[
        &[("Rock_LOD0", 0.0), ("Rock_LOD1", 0.0)],
        &[("Rock_LOD0", 9.0), ("Rock_LOD1", 10.0)],
    ]);
    own_places.root.children[1].children[0].meshes = vec![0];
    own_places.root.children[1].children[1].meshes = vec![1];
    check_stays_apart(own_places);
}

/// The detailed level may be under that node, as an FBX with geometry transforms has it.
#[test]
fn a_level_without_a_mesh_of_its_own_leaves_the_others_apart() {
    let mut scene = fbx(&[&[("Rock_LOD0", 0.0), ("Rock_LOD1", 0.0), ("Rock_LOD2", 0.0)]]);
    let detailed = &mut scene.root.children[0].children[0];
    let meshes = std::mem::take(&mut detailed.meshes);
    detailed.children.push(node("", meshes, at(0.0)));
    check_stays_apart(scene);
}

#[test]
fn a_turned_group_with_the_same_mesh_does_not_turn_the_levels_of_another() {
    for turned_first in [true, false] {
        let mut scene = fbx(&[
            &[("Rock_LOD0", 0.0)],
            &[("Rock_LOD0", 0.0), ("Rock_LOD1", 0.0)],
        ]);
        scene.root.children[0].transform = quarter_turn();
        // Both groups show mesh 1.
        scene.root.children[0].children[0].meshes = vec![1];
        if !turned_first {
            scene.root.children.reverse();
        }

        group(&mut scene);

        assert_eq!(fbx_levels(&scene), [vec![0], vec![1, 2]]);
        let level = &scene.meshes[1].lods.as_ref().unwrap().levels[0];
        assert_eq!(level.vertices[2], Vec3::y());
    }
}

#[test]
fn placements_count_the_turned_and_scaled_parents() {
    let scale = |scale: f32| nalgebra_glm::scaling(&Vec3::repeat(scale));
    let group_of = |transform, children| ImportedNode {
        children,
        ..node("Group", Vec::new(), transform)
    };
    let mut scene = scene(Vec::new());
    scene.meshes = vec![triangle("Rock_LOD0"), triangle("Rock_LOD1")];
    // The first two groups put their rocks at (10, 2, 0), turned and twice as large.
    scene.root.children = vec![
        group_of(
            at(10.0) * quarter_turn() * scale(2.0),
            vec![node("Rock_LOD0", vec![0], at(1.0))],
        ),
        group_of(
            nalgebra_glm::translation(&Vec3::new(10.0, 1.0, 0.0)) * quarter_turn(),
            vec![node("Rock_LOD1", vec![1], at(1.0) * scale(2.0))],
        ),
        group_of(
            at(-5.0) * quarter_turn() * scale(3.0),
            vec![
                node("Copy", vec![0], at(1.0)),
                node("CopyLow", vec![1], at(1.0)),
                node("Apart", vec![1], at(2.0)),
            ],
        ),
    ];

    group(&mut scene);

    let level = &scene.meshes[0].lods.as_ref().unwrap().levels[0];
    for (vertex, expected) in level.vertices.iter().zip(&scene.meshes[0].positions) {
        assert!((vertex - expected).norm() < 1e-5, "{vertex}");
    }
    assert!(scene.root.children[1].children[0].only_lods);
    let copies = &scene.root.children[2].children;
    let kept = [0, 1, 2].map(|copy| !copies[copy].meshes.is_empty());
    assert_eq!(kept, [true, false, true]);
}

#[test]
fn an_fbx_from_blender_groups_by_its_object_names() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/models/fbx/Lods.fbx");
    let mut scene = super::super::import(&FolderSource, &path).unwrap();

    group(&mut scene);

    fn visit<'a>(node: &'a ImportedNode, shown: &mut Vec<(&'a str, usize)>) {
        shown.push((&node.name, node.meshes.len()));
        node.children.iter().for_each(|child| visit(child, shown));
    }
    let mut shown = Vec::new();
    visit(&scene.root, &mut shown);
    shown.retain(|(name, _)| name.contains("Rock"));
    shown.sort_unstable();
    assert_eq!(
        shown,
        [
            ("FarRock", 1),
            ("RockBack", 1),
            ("RockBackLow", 0),
            ("Rock_LOD0", 1),
            ("Rock_LOD1", 0),
        ]
    );
    let detailed = scene.meshes.iter().find(|mesh| mesh.lods.is_some());
    let detailed = detailed.unwrap();
    let level = &detailed.lods.as_ref().unwrap().levels[0];
    assert_eq!((detailed.indices.len(), level.indices.len()), (6, 3));
    // The triangle is one half of the quad.
    for vertex in &level.vertices {
        let is_corner = |corner: &Vec3| (corner - vertex).norm() < 1e-4;
        assert!(detailed.positions.iter().any(is_corner), "{vertex}");
    }
}
