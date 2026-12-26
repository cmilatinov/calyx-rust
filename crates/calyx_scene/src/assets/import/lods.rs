//! Levels of detail: turns the meshes a model names `<name>_LOD<n>` into the levels of one mesh.

use std::collections::BTreeMap;

use nalgebra_glm::{Mat3, Mat4, Vec3};

use super::{ImportedMesh, ImportedNode, ImportedScene};
use crate::assets::mesh::{Mesh, MeshLods};

/// Makes the meshes of `scene` whose names differ only in the number of an `_LOD<n>` suffix the
/// levels of the one with the lowest number, which keeps its name.
///
/// A mesh with several materials is one [`ImportedMesh`] per material. Each part of the most
/// detailed level takes the parts with its material as its levels, and an empty level where a
/// simpler one has none. A level that uses a material the most detailed one does not is left out.
/// Geometry moves into the space of the most detailed level's node, so each level stays where the
/// file places it. Skinned meshes stay apart, as do meshes no node of the scene shows.
pub(super) fn group(scene: &mut ImportedScene) {
    let mut placements = vec![None; scene.meshes.len()];
    find_placements(&scene.root, &Mat4::identity(), &mut placements);
    let mut models: BTreeMap<String, BTreeMap<u32, Vec<usize>>> = BTreeMap::new();
    for (index, mesh) in scene.meshes.iter().enumerate() {
        if let (Some((name, level)), Some(_)) = (split_name(&mesh.name), placements[index]) {
            let levels = models.entry(name.to_string()).or_default();
            levels.entry(level).or_default().push(index);
        }
    }
    models.retain(|_, levels| {
        let mut parts = levels.values().flatten();
        levels.len() > 1 && parts.all(|&part| scene.meshes[part].bones.is_empty())
    });

    let mut is_level = vec![false; scene.meshes.len()];
    for (name, levels) in models {
        let mut levels = levels.into_iter();
        let Some((_, full)) = levels.next() else {
            continue;
        };
        let mut lods: Vec<Vec<Mesh>> = full.iter().map(|_| Vec::new()).collect();
        for (number, parts) in levels {
            for &part in &parts {
                is_level[part] = true;
            }
            let Some(parts) = match_parts(&scene.meshes, &full, &parts) else {
                log::warn!(
                    "{name}_LOD{number} uses a material that the most detailed level of {name} \
                     does not, so it is left out"
                );
                continue;
            };
            for ((&full, part), lods) in full.iter().zip(parts).zip(&mut lods) {
                let mut level = part
                    .map(|part| std::mem::take(&mut scene.meshes[part]))
                    .unwrap_or_default();
                let to_full = part
                    .and_then(|part| Some((placements[full]?.try_inverse()?, placements[part]?)))
                    .map(|(full_from_root, root_from_part)| full_from_root * root_from_part);
                if let Some(to_full) = to_full {
                    transform(&mut level, &to_full);
                }
                lods.push(Mesh::from_imported(&level));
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
    remove_levels(scene, &is_level);
}

/// The name before the `_LOD<n>` suffix of `name`, and `n`.
fn split_name(name: &str) -> Option<(&str, u32)> {
    let (name, level) = name.rsplit_once("_LOD")?;
    let digits = level.bytes().all(|byte| byte.is_ascii_digit());
    Some((name, level.parse().ok().filter(|_| digits)?))
}

/// Sets each mesh's entry of `placements` to the transform from the space of the first node that
/// shows it to the root's.
fn find_placements(node: &ImportedNode, parent: &Mat4, placements: &mut [Option<Mat4>]) {
    let root_from_node = parent * node.transform;
    for &mesh in &node.meshes {
        placements[mesh].get_or_insert(root_from_node);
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

/// Moves the geometry of `mesh` by `matrix`.
fn transform(mesh: &mut ImportedMesh, matrix: &Mat4) {
    // Levels that share a placement, as most do, keep their vertices bit for bit.
    if (matrix - Mat4::identity()).abs().max() < 1e-6 {
        return;
    }
    let linear: Mat3 = matrix.fixed_view::<3, 3>(0, 0).into_owned();
    let normals = linear.try_inverse().unwrap_or(linear).transpose();
    for position in &mut mesh.positions {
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

/// Takes the meshes marked in `is_level` out of `scene`, and marks the nodes left without a
/// purpose.
fn remove_levels(scene: &mut ImportedScene, is_level: &[bool]) {
    let mut kept = 0;
    let indices: Vec<Option<usize>> = is_level
        .iter()
        .map(|&is_level| {
            (!is_level).then(|| {
                kept += 1;
                kept - 1
            })
        })
        .collect();
    let mut index = 0;
    scene.meshes.retain(|_| {
        index += 1;
        !is_level[index - 1]
    });
    remap_node(&mut scene.root, &indices);
}

fn remap_node(node: &mut ImportedNode, indices: &[Option<usize>]) {
    let shown = node.meshes.len();
    node.meshes.retain_mut(|mesh| match indices[*mesh] {
        Some(index) => {
            *mesh = index;
            true
        }
        None => false,
    });
    node.only_lods = shown > 0 && node.meshes.is_empty() && node.children.is_empty();
    for child in &mut node.children {
        remap_node(child, indices);
    }
}

#[cfg(test)]
mod tests;
