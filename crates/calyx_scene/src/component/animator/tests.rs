use super::*;
use crate::assets::animation::Animation;
use crate::assets::animation_graph::{AnimationClip, AnimationMotion, AnimationNode};
use crate::assets::mesh::BoneTransform;

/// The `TwoSkins` model: two meshes skinned by one joint tree, the body's skin listing
/// [Hip, Spine] and the arm's [Arm, Spine, Hip], instantiated with an animator playing its
/// one-second bend clip. Returns the assets, which own the registries, and the scene with
/// its root.
fn two_skins_scene() -> (
    crate::test_support::TestAssets,
    Registries,
    Scene,
    GameObject,
) {
    let test_assets = crate::test_support::TestAssets::models();
    let assets = test_assets.registries();
    let path = test_assets.fixtures_root().join("gltf/TwoSkins.gltf");
    let registry = assets.assets();
    let prefab = registry
        .load_by_path::<crate::scene::Prefab>(&path)
        .unwrap();
    let animation = registry
        .asset_meta_from_path(&path)
        .unwrap()
        .children
        .into_iter()
        .find(|id| registry.loaded_by_id::<Animation>(*id).is_some())
        .unwrap();
    let mut graph = AnimationGraph::default();
    let start = Uuid::new_v4();
    graph.add_node(AnimationNode {
        id: start,
        name: "Bend".to_string(),
        motion: AnimationMotion::AnimationClip(AnimationClip {
            animation: AssetRef::from_id(animation),
            ..Default::default()
        }),
        position: Default::default(),
    });
    graph.start_node = Some(start);
    let graph = registry
        .create("two_skins_graph".to_string(), graph)
        .unwrap();

    let mut scene = assets.scene();
    let root = scene.instantiate_prefab(&prefab.read(), None).unwrap();
    scene.add_component(
        root,
        ComponentAnimator {
            animation_graph: AssetRef::from_id(graph.id()),
            ..Default::default()
        },
    );
    (test_assets, assets, scene, root)
}

/// The animator's time and each skinned mesh's palette, as bytes so poses compare.
fn pose_of(scene: &Scene, root: GameObject) -> (TimeType, Vec<Vec<u8>>) {
    let time = scene
        .read_component::<ComponentAnimator, _, _>(root, |c| c.time)
        .unwrap();
    let poses = scene
        .descendants_with::<ComponentSkinnedMesh>(root)
        .map(|mesh| {
            scene
                .read_component::<ComponentSkinnedMesh, _, _>(mesh, |c| {
                    bytemuck::cast_slice::<BoneTransform, u8>(&c.bone_transforms).to_vec()
                })
                .unwrap()
        })
        .collect();
    (time, poses)
}

#[test]
fn a_disabled_animator_neither_advances_nor_poses_until_re_enabled() {
    let (_test_assets, _assets, mut scene, root) = two_skins_scene();
    assert!(scene.set_component_enabled::<ComponentAnimator>(root, false));
    let mut runner = crate::test_support::HeadlessSceneRunner::from_scene(scene);
    runner.step_many(2);
    let (time, poses) = pose_of(runner.scene(), root);
    assert_eq!(time, 0.0);
    assert!(
        poses.iter().all(Vec::is_empty),
        "a mesh never posed keeps drawing its rest pose"
    );

    assert!(runner
        .scene_mut()
        .set_component_enabled::<ComponentAnimator>(root, true));
    runner.step();
    let (posed_time, posed) = pose_of(runner.scene(), root);
    assert!(posed_time > 0.0);
    assert!(posed.iter().all(|pose| !pose.is_empty()));

    assert!(runner
        .scene_mut()
        .set_component_enabled::<ComponentAnimator>(root, false));
    runner.step_many(3);
    assert_eq!(
        pose_of(runner.scene(), root),
        (posed_time, posed.clone()),
        "a disabled animator keeps its meshes in the last pose it wrote"
    );

    assert!(runner
        .scene_mut()
        .set_component_enabled::<ComponentAnimator>(root, true));
    runner.step();
    let (time, poses) = pose_of(runner.scene(), root);
    assert!(
        time > posed_time,
        "enabled again, it advances from where it stopped"
    );
    assert_ne!(poses, posed);
}

#[test]
fn skinned_meshes_ordering_bones_differently_each_follow_their_own_bones() {
    // Halfway through the clip the hip has moved 1 along z and the spine has turned 45
    // degrees about z; the arm on the spine has no channel and turns with it.
    let (_test_assets, assets, mut scene, root) = two_skins_scene();
    scene.write_component::<ComponentAnimator, _>(root, |c| {
        c.step(&assets);
        c.advance(0.5);
    });
    ComponentAnimator::pose(HookTarget::new(root), &assets, &mut scene, root, None);

    let hip = nalgebra_glm::translation(&Vec3::new(0.0, 0.0, 1.0));
    let spine = nalgebra_glm::translation(&Vec3::new(0.0, 1.0, 1.0))
        * nalgebra_glm::rotation(std::f32::consts::FRAC_PI_4, &Vec3::z())
        * nalgebra_glm::translation(&Vec3::new(0.0, -1.0, 0.0));
    let expected = HashMap::from([("Hip", hip), ("Spine", spine), ("Arm", spine)]);
    let skinned_meshes = scene
        .descendants_with::<ComponentSkinnedMesh>(root)
        .collect::<Vec<_>>();
    assert_eq!(skinned_meshes.len(), 2);
    for skinned_mesh in skinned_meshes {
        let (mesh, bone_transforms) = scene
            .read_component::<ComponentSkinnedMesh, _, _>(skinned_mesh, |c| {
                (c.mesh.get_ref(&assets).unwrap(), c.bone_transforms.clone())
            })
            .unwrap();
        let mesh = mesh.read();
        assert_eq!(bone_transforms.len(), mesh.bones.len());
        for (vertex, indices) in mesh.vertices.iter().zip(&mesh.bone_indices) {
            // Every vertex follows a single bone with full weight.
            let index = indices.x as usize;
            let name = mesh
                .bones
                .iter()
                .find_map(|(name, bone)| (bone.index == index).then_some(name.as_str()))
                .unwrap();
            let point = vertex.push(1.0);
            let skinned = Mat4::from(bone_transforms[index].transform) * point;
            let want = expected[name] * point;
            assert!(
                (skinned - want).norm() < 1e-5,
                "vertex {vertex:?} of a mesh following {name}: got {skinned:?}, want {want:?}"
            );
        }
    }
}

#[test]
fn a_blend_of_parameters_drops_a_trigger_that_was_taken_back() {
    let trigger = (Uuid::new_v4(), AnimationParameterValue::Trigger);
    let speed = (Uuid::new_v4(), AnimationParameterValue::Float(1.0));
    let before = AnimationParameters(HashMap::from([trigger, speed]));
    let after = AnimationParameters(HashMap::from([speed]));
    let blended = before.lerp(after, 0.5).0;
    assert_eq!(blended.keys().collect::<Vec<_>>(), [&speed.0]);
}
