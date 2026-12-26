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
#[derive(Clone, Copy)]
struct LevelPlace {
    /// The mesh it is a level of.
    full: usize,
    /// From the level's space to that mesh's.
    full_from_level: Mat4,
    /// The largest entry of the placements this comes from, which its rounding error grows with.
    size: f32,
}

impl LevelPlace {
    /// The place of the node `level` beside the node `full`, or `None` when that is scaled to
    /// nothing.
    fn new(full: &PlacedNode, level: &PlacedNode) -> Option<Self> {
        let largest = |placed: &PlacedNode| placed.root_from_node.abs().max();
        Some(Self {
            full: *full.node.meshes.first()?,
            full_from_level: full.root_from_node.try_inverse()? * level.root_from_node,
            size: largest(full).max(largest(level)),
        })
    }

    /// Whether a node at `root_from_level` has this place beside one at `root_from_full`.
    fn is_at(&self, root_from_full: &Mat4, root_from_level: &Mat4) -> bool {
        same_place(
            &(root_from_full * self.full_from_level),
            root_from_level,
            self.size,
        )
    }
}

/// A node that is the most detailed level of the name `name`, with its simpler levels by number.
struct Model<'a> {
    name: &'a str,
    full: usize,
    levels: BTreeMap<u32, usize>,
}

/// Makes the nodes of `scene` whose names differ only in the number of an `_LOD<n>` suffix the
/// levels of one mesh, that of the node with the lowest number.
///
/// Names belong to nodes, and nodes can share a mesh, so the nodes are grouped and not the
/// meshes. Nodes are only grouped when the file is clear about which belong together. Else a
/// warning is logged and they stay as they are: see [`find_models`] for the nodes of one name, and
/// nodes that share a detailed mesh must agree on its levels.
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
    let mut names: BTreeMap<&str, BTreeMap<u32, Vec<usize>>> = BTreeMap::new();
    for (index, placed) in nodes.iter().enumerate() {
        for &mesh in &placed.node.meshes {
            placements[mesh].push(placed.root_from_node);
        }
        if let Some((name, level)) = split_name(&placed.node.name_in_file) {
            let levels = names.entry(name).or_default();
            levels.entry(level).or_default().push(index);
        }
    }
    let has_mesh = |&node: &usize| !nodes[node].node.meshes.is_empty();
    let is_skinned = |&node: &usize| {
        let mut meshes = nodes[node].node.meshes.iter();
        meshes.any(|&mesh| !scene.meshes[mesh].bones.is_empty())
    };
    names.retain(|_, levels| {
        let mut all = levels.values().flatten();
        levels.len() > 1 && all.clone().any(has_mesh) && !all.any(is_skinned)
    });

    let mut models: BTreeMap<&[usize], Vec<Model>> = BTreeMap::new();
    for (name, levels) in names {
        let all_have_meshes = levels.values().flatten().all(has_mesh);
        let Some(found) = find_models(&nodes, name, &levels).filter(|_| all_have_meshes) else {
            log::warn!(
                "It is unclear which objects named {name}_LOD<n> belong together, so all stay apart"
            );
            continue;
        };
        for model in found {
            let meshes = &nodes[model.full].node.meshes;
            models.entry(meshes).or_default().push(model);
        }
    }

    let mut roles = vec![None; nodes.len()];
    let mut places: Vec<Vec<LevelPlace>> = scene.meshes.iter().map(|_| Vec::new()).collect();
    for models in models.values() {
        let first = &models[0];
        if !models[1..].iter().all(|model| agree(&nodes, first, model)) {
            log::warn!(
                "Objects share the mesh of {}_LOD<n> but have different levels, so all stay apart",
                first.name
            );
            continue;
        }
        for model in models {
            roles[model.full] = Some(Role::Full);
            for &level in model.levels.values() {
                roles[level] = Some(Role::Level);
            }
        }
        add_levels(&mut scene.meshes, &mut places, &nodes, first);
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

/// The nodes of the lowest number in `levels` that have simpler levels, for the name `name`.
///
/// A simpler level belongs to the node of the lowest number that has the same parent, or that is
/// above it. When there are several, or none, it belongs to the one in the same place. `None`,
/// since the file is unclear, when
/// - that does not leave one node,
/// - another node that has the lowest number or shows the same detailed mesh is nearer, or
/// - two nodes are the same level of one node.
fn find_models<'a>(
    nodes: &[PlacedNode],
    name: &'a str,
    levels: &BTreeMap<u32, Vec<usize>>,
) -> Option<Vec<Model<'a>>> {
    let mut levels = levels.iter();
    let (_, fulls) = levels.next()?;
    let mut levels_of: BTreeMap<usize, BTreeMap<u32, usize>> = BTreeMap::new();
    for (&number, simpler) in levels {
        for &node in simpler {
            let level = &nodes[node];
            let is_related = |&full: &usize| {
                let above = |&node: &usize| (node != 0).then(|| nodes[node].parent);
                nodes[full].parent == level.parent
                    || std::iter::successors(Some(level.parent), above).any(|node| node == full)
            };
            let mut found: Vec<usize> = fulls.iter().copied().filter(is_related).collect();
            if found.len() != 1 {
                let candidates = if found.is_empty() { fulls } else { &found };
                let is_here = |&full: &usize| {
                    same_place(&nodes[full].root_from_node, &level.root_from_node, 0.0)
                };
                found = candidates.iter().copied().filter(is_here).collect();
            }
            let &[full] = found.as_slice() else {
                return None;
            };
            // Compares whole placements, since copies can be turned about one origin.
            let distance =
                |index: usize| (nodes[index].root_from_node - level.root_from_node).norm();
            let nearest = distance(full);
            let fits_another = (0..nodes.len()).any(|other| {
                (fulls.contains(&other) || nodes[other].node.meshes == nodes[full].node.meshes)
                    && distance(other) < nearest
            });
            let levels = levels_of.entry(full).or_default();
            if fits_another || levels.insert(number, node).is_some() {
                return None;
            }
        }
    }
    let models = levels_of.into_iter();
    let models = models.map(|(full, levels)| Model { name, full, levels });
    Some(models.collect())
}

/// Whether two models with the same detailed mesh have the same levels in the same places.
fn agree(nodes: &[PlacedNode], a: &Model, b: &Model) -> bool {
    let [full_a, full_b] = [a, b].map(|model| &nodes[model.full]);
    a.levels.len() == b.levels.len()
        && a.levels.values().zip(b.levels.values()).all(|(&a, &b)| {
            nodes[a].node.meshes == nodes[b].node.meshes
                && LevelPlace::new(full_a, &nodes[a]).is_some_and(|place| {
                    place.is_at(&full_b.root_from_node, &nodes[b].root_from_node)
                })
        })
}

/// Gives the detailed mesh of `model` its simpler levels, and adds where it draws them to
/// `places`.
fn add_levels(
    meshes: &mut [ImportedMesh],
    places: &mut [Vec<LevelPlace>],
    nodes: &[PlacedNode],
    model: &Model,
) {
    let name = model.name;
    let full_node = &nodes[model.full];
    let full = &full_node.node.meshes;
    let mut lods: Vec<Vec<Mesh>> = full.iter().map(|_| Vec::new()).collect();
    for (number, &level) in &model.levels {
        let level = &nodes[level];
        let parts = &level.node.meshes;
        let is_full = parts.iter().any(|part| full.contains(part));
        let (Some(place), false) = (LevelPlace::new(full_node, level), is_full) else {
            continue;
        };
        let full_from_level = place.full_from_level;
        let is_moved = level.root_from_node != full_node.root_from_node;
        for &part in parts {
            places[part].push(place);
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
                if is_moved {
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
                        let mut fulls = placements[place.full].iter();
                        fulls.any(|full| place.is_at(full, root_from_node))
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
