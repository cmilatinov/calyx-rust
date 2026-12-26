//! Levels of detail: turns the meshes a model names `<name>_LOD<n>` into the levels of one mesh.

use std::collections::BTreeMap;

use nalgebra_glm::{Mat3, Mat4, Vec3};

use super::{ImportedMesh, ImportedNode, ImportedScene};
use crate::assets::mesh::{Mesh, MeshLods};

/// A node of the tree. [`placed_nodes`] lists them in the order [`for_each_node`] visits them.
struct PlacedNode<'a> {
    node: &'a ImportedNode,
    /// Index of the parent in the list. The root has its own.
    parent: usize,
    root_from_node: Mat4,
}

/// What a node named `_LOD<n>` shows.
#[derive(Clone, Copy, PartialEq)]
enum Role {
    /// The most detailed level.
    Full,
    /// A simpler level of a node that is [`Role::Full`].
    Level,
}

/// Where a mesh is drawn as a level of another, so that nodes need not show it there.
struct LevelPlace {
    /// The mesh it is a level of.
    full: usize,
    /// From the level's space to that mesh's.
    full_from_level: Mat4,
    /// The largest entry of the placements this comes from, which its rounding error grows with.
    size: f32,
}

/// Makes the nodes of `scene` whose names differ only in the number of an `_LOD<n>` suffix the
/// levels of one mesh, that of the node with the lowest number.
///
/// Names belong to nodes, and nodes can share a mesh, so the nodes are grouped and not the
/// meshes. [`find_levels`] pairs each simpler level with its most detailed node, or leaves all
/// nodes of a name as they are.
///
/// A mesh with several materials is one [`ImportedMesh`] per material. Each part of the most
/// detailed level takes the parts with its material as its levels, and an empty level where a
/// simpler one has none. A level that uses a material the most detailed one does not is left out.
/// Geometry moves into the space of the most detailed level's node, so each level stays where the
/// file places it. Skinned meshes stay apart.
///
/// All nodes that show the detailed mesh draw its levels, so each node that shows a level in the
/// same place beside one of them loses it, whatever its name. A node that shows the level's mesh
/// anywhere else keeps it.
pub(super) fn group(scene: &mut ImportedScene) {
    let nodes = placed_nodes(&scene.root);
    let mut placements = vec![Vec::new(); scene.meshes.len()];
    let mut models: BTreeMap<&str, BTreeMap<u32, Vec<usize>>> = BTreeMap::new();
    for (index, placed) in nodes.iter().enumerate() {
        for &mesh in &placed.node.meshes {
            placements[mesh].push(placed.root_from_node);
        }
        if let (Some((name, level)), false) =
            (split_name(&placed.node.name), placed.node.meshes.is_empty())
        {
            let levels = models.entry(name).or_default();
            levels.entry(level).or_default().push(index);
        }
    }
    let is_skinned = |&node: &usize| {
        let mut meshes = nodes[node].node.meshes.iter();
        meshes.any(|&mesh| !scene.meshes[mesh].bones.is_empty())
    };
    models.retain(|_, levels| levels.len() > 1 && !levels.values().flatten().any(is_skinned));

    let mut roles = vec![None; nodes.len()];
    let mut places: Vec<Vec<LevelPlace>> = scene.meshes.iter().map(|_| Vec::new()).collect();
    for (name, levels) in models {
        let Some(levels_of) = find_levels(&nodes, &levels) else {
            log::warn!(
                "It is unclear which objects named {name}_LOD<n> belong together, so all stay apart"
            );
            continue;
        };
        for (full_node, levels) in levels_of {
            roles[full_node] = Some(Role::Full);
            for &node in levels.values() {
                roles[node] = Some(Role::Level);
            }
            let full = &nodes[full_node];
            // Another node with the mesh may have brought its levels already.
            let mut parts = full.node.meshes.iter();
            if parts.all(|&part| scene.meshes[part].lods.is_none()) {
                let levels = levels
                    .into_iter()
                    .map(|(level, node)| (level, &nodes[node]));
                add_levels(&mut scene.meshes, &mut places, name, full, levels);
            }
        }
    }
    remove_levels(scene, &roles, &places, &placements);
}

/// The nodes of the tree of `root`, each with its placement.
fn placed_nodes(root: &ImportedNode) -> Vec<PlacedNode<'_>> {
    fn push<'a>(
        node: &'a ImportedNode,
        parent: usize,
        root_from_parent: &Mat4,
        nodes: &mut Vec<PlacedNode<'a>>,
    ) {
        let index = nodes.len();
        let root_from_node = root_from_parent * node.transform;
        nodes.push(PlacedNode {
            node,
            parent,
            root_from_node,
        });
        for child in &node.children {
            push(child, index, &root_from_node, nodes);
        }
    }
    let mut nodes = Vec::new();
    push(root, 0, &Mat4::identity(), &mut nodes);
    nodes
}

/// The simpler levels of each node of the lowest number in `levels`, by their number.
///
/// A level goes with the node of the lowest number under its own parent, else with the one whose
/// placement is nearest. `None` when that gives a node two levels of one number, or when a node
/// with another name shows the same detailed mesh and is nearer to the level.
fn find_levels(
    nodes: &[PlacedNode],
    levels: &BTreeMap<u32, Vec<usize>>,
) -> Option<BTreeMap<usize, BTreeMap<u32, usize>>> {
    let mut levels = levels.iter();
    let (_, fulls) = levels.next()?;
    let mut levels_of: BTreeMap<_, _> = fulls.iter().map(|&full| (full, BTreeMap::new())).collect();
    for (&number, simpler) in levels {
        for &node in simpler {
            let level = &nodes[node];
            // Compares whole placements, since copies can be turned about one origin.
            let distance =
                |index: usize| (nodes[index].root_from_node - level.root_from_node).norm();
            let is_elsewhere = |index: usize| nodes[index].parent != level.parent;
            let &full = fulls.iter().min_by(|&&a, &&b| {
                let by_parent = is_elsewhere(a).cmp(&is_elsewhere(b));
                by_parent.then_with(|| distance(a).total_cmp(&distance(b)))
            })?;
            let nearest = distance(full);
            let fits_another = (0..nodes.len()).any(|copy| {
                nodes[copy].node.meshes == nodes[full].node.meshes
                    && !fulls.contains(&copy)
                    && distance(copy) < nearest
            });
            if fits_another || levels_of.get_mut(&full)?.insert(number, node).is_some() {
                return None;
            }
        }
    }
    Some(levels_of)
}

/// Gives the meshes of the node `full` their simpler levels, the meshes of the nodes `levels`, and
/// adds where it draws them to `places`.
fn add_levels<'a>(
    meshes: &mut [ImportedMesh],
    places: &mut [Vec<LevelPlace>],
    name: &str,
    full: &PlacedNode,
    levels: impl Iterator<Item = (u32, &'a PlacedNode<'a>)>,
) {
    let Some(full_from_root) = full.root_from_node.try_inverse() else {
        return;
    };
    let root_from_full = full.root_from_node;
    let full = &full.node.meshes;
    let mut lods: Vec<Vec<Mesh>> = full.iter().map(|_| Vec::new()).collect();
    for (number, level) in levels {
        let parts = &level.node.meshes;
        if parts.iter().any(|part| full.contains(part)) {
            continue;
        }
        let root_from_level = level.root_from_node;
        let full_from_level = full_from_root * root_from_level;
        let size = root_from_full.abs().max().max(root_from_level.abs().max());
        for &part in parts {
            places[part].push(LevelPlace {
                full: full[0],
                full_from_level,
                size,
            });
        }
        let Some(matched) = match_parts(meshes, full, parts) else {
            log::warn!(
                "{name}_LOD{number} uses a material that the most detailed level of {name} does \
                 not, so it is left out"
            );
            continue;
        };
        for (part, lods) in matched.into_iter().zip(&mut lods) {
            let mut level = Mesh::new();
            if let Some(part) = part {
                level = Mesh::from_imported(&meshes[part]);
                // Levels that share a placement, as most do, keep their vertices bit for bit.
                if root_from_level != root_from_full {
                    transform(&mut level, &full_from_level);
                }
            }
            lods.push(level);
        }
    }
    let (center, radius) = bounding_sphere(meshes, full);
    for (&part, levels) in full.iter().zip(lods) {
        if !levels.is_empty() {
            meshes[part].lods = Some(MeshLods {
                levels,
                center,
                radius,
            });
        }
    }
}

/// The name before the `_LOD<n>` suffix of `name`, and `n`.
fn split_name(name: &str) -> Option<(&str, u32)> {
    let (name, level) = name.rsplit_once("_LOD")?;
    let digits = level.bytes().all(|byte| byte.is_ascii_digit());
    Some((name, level.parse().ok().filter(|_| digits)?))
}

/// The part of `parts` that each part of `full` draws, by material, and in order between parts
/// with one material. `None` when a part has no counterpart in `full`.
fn match_parts(
    meshes: &[ImportedMesh],
    full: &[usize],
    parts: &[usize],
) -> Option<Vec<Option<usize>>> {
    let mut matched = vec![None; full.len()];
    for &part in parts {
        let slot = (0..full.len()).find(|&slot| {
            matched[slot].is_none() && meshes[full[slot]].material == meshes[part].material
        })?;
        matched[slot] = Some(part);
    }
    Some(matched)
}

/// Whether two placements are the same but for rounding, of matrices with entries up to `size`
/// for where they are.
fn same_place(a: &Mat4, b: &Mat4, size: f32) -> bool {
    let turn = |matrix: &Mat4| matrix.fixed_view::<3, 3>(0, 0).abs().max();
    let difference = a - b;
    turn(&difference) <= 1e-5 * turn(a) && difference.abs().max() <= 1e-5 * a.abs().max().max(size)
}

/// Moves the geometry of `mesh` by `matrix`.
fn transform(mesh: &mut Mesh, matrix: &Mat4) {
    let linear: Mat3 = matrix.fixed_view::<3, 3>(0, 0).into_owned();
    let normals = linear.try_inverse().unwrap_or(linear).transpose();
    for position in &mut mesh.vertices {
        *position = matrix.transform_point(&(*position).into()).coords;
    }
    for normal in &mut mesh.normals {
        *normal = (normals * *normal).try_normalize(0.0).unwrap_or(*normal);
    }
    let mirrors = linear.determinant() < 0.0;
    for tangent in &mut mesh.tangents {
        let direction = linear * tangent.xyz();
        let direction = direction.try_normalize(0.0).unwrap_or(direction);
        let handedness = if mirrors { -tangent.w } else { tangent.w };
        *tangent = direction.push(handedness);
    }
    if mirrors {
        for triangle in mesh.indices.as_chunks_mut::<3>().0 {
            triangle.swap(1, 2);
        }
    }
}

/// The center and radius of a sphere around the parts `parts` of one mesh.
fn bounding_sphere(meshes: &[ImportedMesh], parts: &[usize]) -> (Vec3, f32) {
    let positions = || parts.iter().flat_map(|&part| &meshes[part].positions);
    let Some(&first) = positions().next() else {
        return (Vec3::zeros(), 0.0);
    };
    let (least, greatest) = positions().fold((first, first), |(least, greatest), position| {
        (least.inf(position), greatest.sup(position))
    });
    let center = (least + greatest) / 2.0;
    let radius = positions()
        .map(|position| (position - center).norm())
        .fold(0.0, f32::max);
    (center, radius)
}

/// Takes the meshes in `places` off the nodes that show them where they are drawn as levels, marks
/// the nodes that leaves without a purpose, and drops the meshes no node shows any more.
fn remove_levels(
    scene: &mut ImportedScene,
    roles: &[Option<Role>],
    places: &[Vec<LevelPlace>],
    placements: &[Vec<Mat4>],
) {
    let mut kept: Vec<bool> = places.iter().map(Vec::is_empty).collect();
    let mut roles = roles.iter().copied();
    for_each_node(
        &mut scene.root,
        &Mat4::identity(),
        &mut |node, root_from_node| {
            let role = roles.next().flatten();
            let shown = node.meshes.len();
            node.meshes.retain(|&mesh| {
                // A mesh can be the detailed one here and a level elsewhere.
                let is_level = role != Some(Role::Full)
                    && places[mesh].iter().any(|place| {
                        placements[place.full].iter().any(|full| {
                            let root_from_level = full * place.full_from_level;
                            same_place(&root_from_level, root_from_node, place.size)
                        })
                    });
                kept[mesh] |= !is_level;
                !is_level
            });
            if role == Some(Role::Level) && !node.meshes.is_empty() {
                log::warn!(
                    "{} does not fit the detailed mesh it is named after, so it stays a mesh of \
                     its own",
                    node.name
                );
            }
            node.only_lods = shown > 0 && node.meshes.is_empty() && node.children.is_empty();
        },
    );
    let mut index = 0;
    let indices: Vec<usize> = kept
        .iter()
        .map(|&kept| {
            index += usize::from(kept);
            index - usize::from(kept)
        })
        .collect();
    let mut kept = kept.into_iter();
    scene.meshes.retain(|_| kept.next().unwrap_or(true));
    for_each_node(&mut scene.root, &Mat4::identity(), &mut |node, _| {
        for mesh in &mut node.meshes {
            *mesh = indices[*mesh];
        }
    });
}

/// Calls `visit` with `node` and every node under it, each with its transform to the root's space.
fn for_each_node(
    node: &mut ImportedNode,
    parent: &Mat4,
    visit: &mut impl FnMut(&mut ImportedNode, &Mat4),
) {
    let root_from_node = parent * node.transform;
    visit(node, &root_from_node);
    for child in &mut node.children {
        for_each_node(child, &root_from_node, visit);
    }
}

#[cfg(test)]
mod tests;
