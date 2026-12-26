//! Levels of detail: turns the meshes a model names `<name>_LOD<n>` into the levels of one mesh.

use std::collections::BTreeMap;

use nalgebra_glm::{Mat3, Mat4, Vec3};

use super::{ImportedMesh, ImportedNode, ImportedScene};
use crate::assets::mesh::{Mesh, MeshLods};

/// Where a simpler level belongs: what its nodes are compared with to tell whether they place the
/// level or a mesh of its own.
struct LevelPlace {
    /// A part of the most detailed level.
    full: usize,
    /// From the level's space to that part's.
    full_from_level: Mat4,
}

impl LevelPlace {
    /// The place of the mesh `level` relative to the mesh `full`. Several nodes can show either,
    /// so the two nodes nearest to each other tell it.
    fn new(placements: &[Vec<Mat4>], full: usize, level: usize) -> Self {
        let distance =
            |a: &Mat4, b: &Mat4| (a.fixed_view::<3, 1>(0, 3) - b.fixed_view::<3, 1>(0, 3)).norm();
        let nearest = placements[full]
            .iter()
            .flat_map(|full| placements[level].iter().map(move |level| (full, level)))
            .min_by(|(a, b), (c, d)| distance(a, b).total_cmp(&distance(c, d)));
        Self {
            full,
            full_from_level: nearest
                .and_then(|(full, level)| Some(full.try_inverse()? * level))
                .unwrap_or_else(Mat4::identity),
        }
    }
}

/// Makes the meshes of `scene` whose names differ only in the number of an `_LOD<n>` suffix the
/// levels of the one with the lowest number, which keeps its name.
///
/// A mesh with several materials is one [`ImportedMesh`] per material. Each part of the most
/// detailed level takes the parts with its material as its levels, and an empty level where a
/// simpler one has none. A level that uses a material the most detailed one does not is left out.
/// Geometry moves into the space of the most detailed level's node, so each level stays where the
/// file places it. Skinned meshes stay apart, as do meshes no node of the scene shows.
///
/// A node that places a level where the most detailed one is shown loses it. One that shows the
/// level's mesh anywhere else keeps it as a mesh of its own.
pub(super) fn group(scene: &mut ImportedScene) {
    let mut placements = vec![Vec::new(); scene.meshes.len()];
    find_placements(&scene.root, &Mat4::identity(), &mut placements);
    let mut models: BTreeMap<String, BTreeMap<u32, Vec<usize>>> = BTreeMap::new();
    for (index, mesh) in scene.meshes.iter().enumerate() {
        if let (Some((name, level)), false) = (split_name(&mesh.name), placements[index].is_empty())
        {
            let levels = models.entry(name.to_string()).or_default();
            levels.entry(level).or_default().push(index);
        }
    }
    models.retain(|_, levels| {
        let mut parts = levels.values().flatten();
        levels.len() > 1 && parts.all(|&part| scene.meshes[part].bones.is_empty())
    });

    let mut places: Vec<Option<LevelPlace>> = scene.meshes.iter().map(|_| None).collect();
    for (name, levels) in models {
        let mut levels = levels.into_iter();
        let Some((_, full)) = levels.next() else {
            continue;
        };
        let mut lods: Vec<Vec<Mesh>> = full.iter().map(|_| Vec::new()).collect();
        for (number, parts) in levels {
            let Some(matched) = match_parts(&scene.meshes, &full, &parts) else {
                log::warn!(
                    "{name}_LOD{number} uses a material that the most detailed level of {name} \
                     does not, so it is left out"
                );
                for part in parts {
                    places[part] = Some(LevelPlace::new(&placements, full[0], part));
                }
                continue;
            };
            for ((&full, part), lods) in full.iter().zip(matched).zip(&mut lods) {
                let mut level = Mesh::new();
                if let Some(part) = part {
                    let place = LevelPlace::new(&placements, full, part);
                    level = Mesh::from_imported(&scene.meshes[part]);
                    transform(&mut level, &place.full_from_level);
                    places[part] = Some(place);
                }
                lods.push(level);
            }
        }
        let (center, radius) = bounding_sphere(&scene.meshes, &full);
        for (part, levels) in full.into_iter().zip(lods) {
            if !levels.is_empty() {
                scene.meshes[part].lods = Some(MeshLods {
                    levels,
                    center,
                    radius,
                });
            }
        }
    }
    remove_levels(scene, &places, &placements);
}

/// The name before the `_LOD<n>` suffix of `name`, and `n`.
fn split_name(name: &str) -> Option<(&str, u32)> {
    let (name, level) = name.rsplit_once("_LOD")?;
    let digits = level.bytes().all(|byte| byte.is_ascii_digit());
    Some((name, level.parse().ok().filter(|_| digits)?))
}

/// Adds to each mesh's entry of `placements` the transform to the root's space from that of every
/// node that shows it, in the order of the tree.
fn find_placements(node: &ImportedNode, parent: &Mat4, placements: &mut [Vec<Mat4>]) {
    let root_from_node = parent * node.transform;
    for &mesh in &node.meshes {
        placements[mesh].push(root_from_node);
    }
    for child in &node.children {
        find_placements(child, &root_from_node, placements);
    }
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

/// Whether two placements are the same but for rounding.
fn same_place(a: &Mat4, b: &Mat4) -> bool {
    (a - b).abs().max() <= 1e-5 * a.abs().max().max(1.0)
}

/// Moves the geometry of `mesh` by `matrix`.
fn transform(mesh: &mut Mesh, matrix: &Mat4) {
    // Levels that share a placement, as most do, keep their vertices bit for bit.
    if same_place(matrix, &Mat4::identity()) {
        return;
    }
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

/// Takes the levels in `places` off the nodes that place them where the most detailed level is
/// shown, marks the nodes that leaves without a purpose, and drops the levels no other node shows.
fn remove_levels(
    scene: &mut ImportedScene,
    places: &[Option<LevelPlace>],
    placements: &[Vec<Mat4>],
) {
    let mut kept: Vec<bool> = places.iter().map(Option::is_none).collect();
    for_each_node(
        &mut scene.root,
        &Mat4::identity(),
        &mut |node, root_from_node| {
            let shown = node.meshes.len();
            node.meshes.retain(|&mesh| {
                let is_level = places[mesh].as_ref().is_some_and(|place| {
                    placements[place.full]
                        .iter()
                        .any(|full| same_place(&(full * place.full_from_level), root_from_node))
                });
                kept[mesh] |= !is_level;
                !is_level
            });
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
