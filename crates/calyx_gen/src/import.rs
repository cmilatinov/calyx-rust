//! The `import` command: adds the props `model` made to the project as
//! prefabs. It only writes files, which an open editor notices.
//!
//! Every id comes from the asset's name, so importing a prop again keeps the
//! references to it.

use std::io::Write;
use std::path::{Path, PathBuf};

use calyx_authoring::json::Json;
use calyx_authoring::{ids, TYPE_MATERIAL, TYPE_MESH, TYPE_PREFAB, TYPE_TEXTURE};
use calyx_engine::component::{ComponentCollider, ComponentID, ComponentMesh, ComponentTransform};
use calyx_engine::utils::{uuid_from_str, TypeUuid};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::mesh::TEXTURES;
use crate::model::{Files, Made};
use crate::project::{AssetFile, Collider, Project, ASSET_PREFIX};

/// The namespace of the ids of generated assets and their objects.
pub(crate) const NAMESPACE: Uuid = Uuid::from_u128(0x5b0d8a52_3f0e_4a57_9d0f_27c1be64a390);

/// Writes a prefab with a collider for the prop of every asset file.
pub fn import(project: &Project, assets: &[PathBuf], out: &mut dyn Write) -> Result<(), String> {
    let mut props = Vec::new();
    for path in assets {
        let (name, asset) = project.asset::<AssetFile>(path)?;
        let collider = asset.model_settings(path)?.collider;
        let folder = project.output(&name)?;
        let files = Files::new(&folder, &name);
        let made: Made = std::fs::read(&files.record)
            .ok()
            .filter(|_| files.glb.is_file())
            .and_then(|text| serde_json::from_slice(&text).ok())
            .ok_or_else(|| format!("{name} has no model; run `calyx_gen model`"))?;
        props.push((name, folder, files.leaf, collider, made.report.size));
    }
    for (name, folder, leaf, collider, size) in &props {
        let prefab_name = format!("{ASSET_PREFIX}/{name}/{leaf}");
        let model_name = format!("{prefab_name}_mesh");
        // The importer names a model's parts like this.
        let part = |part: &str| uuid_from_str(&format!("{model_name}/{part}"));
        let mesh = format!("{leaf}_LOD0");
        let mut parts = vec![
            meta_entry(part(&mesh), &mesh, &mesh, TYPE_MESH),
            meta_entry(part(leaf), leaf, leaf, TYPE_MATERIAL),
        ];
        for texture in TEXTURES {
            let texture = format!("{leaf}_{texture}");
            parts.push(meta_entry(part(&texture), &texture, &texture, TYPE_TEXTURE));
        }
        let prefab = prefab(
            &prefab_name,
            leaf,
            part(&mesh),
            part(leaf),
            *collider,
            *size,
        );
        let prefab = serde_json::to_string_pretty(&prefab).expect("JSON values serialize");
        let file = folder.join(format!("{leaf}.cxprefab"));
        write_meta(folder, &model_name, TYPE_PREFAB, parts)
            .and_then(|()| std::fs::write(&file, prefab))
            .and_then(|()| write_meta(folder, &prefab_name, TYPE_PREFAB, Vec::new()))
            .map_err(|err| format!("cannot write the prefab of {name}: {err}"))?;
        let _ = writeln!(out, "{name}: {}", file.display());
    }
    Ok(())
}

/// The prop as one object, standing on its origin.
fn prefab(
    name: &str,
    leaf: &str,
    mesh: Uuid,
    material: Uuid,
    collider: Collider,
    [width, height, depth]: [f64; 3],
) -> Value {
    let object_id = |object: &str| object_id(name, object);
    let root = object_id("root");
    let mut objects = Map::new();
    let mut root_components = object(root, leaf, [0.0; 3]);
    let mesh = mesh.to_string();
    root_components[ComponentMesh::type_uuid().to_string()] =
        json!({ "mesh": mesh, "material": material.to_string() });
    let mut children = Vec::new();
    let collider_type = ComponentCollider::type_uuid().to_string();
    match collider {
        Collider::Hull => {
            root_components[collider_type] = json!({ "shape": { "ConvexHull": { "mesh": mesh } } });
        }
        // A box is centered on its object, and the prop's origin is its base.
        Collider::Box => {
            let id = object_id("collider");
            let mut components = object(id, "Collider", [0.0, height / 2.0, 0.0]);
            let half = [width / 2.0, height / 2.0, depth / 2.0];
            components[collider_type] = json!({ "shape": { "Cuboid": { "half_extents": half } } });
            objects.insert(id.to_string(), components);
            children.push(id.to_string());
        }
    }
    objects.insert(root.to_string(), root_components);
    json!({
        "root": root.to_string(),
        "data": {
            "components": objects,
            "hierarchy": { root.to_string(): children },
            "roots": [root.to_string()],
        },
    })
}

fn object_id(asset: &str, object: &str) -> Uuid {
    ids::uuid_v5(&NAMESPACE, format!("{asset}/objects/{object}").as_bytes())
}

fn object(id: Uuid, name: &str, position: [f64; 3]) -> Value {
    json!({
        ComponentID::type_uuid().to_string(): {
            "id": id.to_string(), "name": name, "visible": true,
        },
        ComponentTransform::type_uuid().to_string(): {
            "transform": {
                "position": position, "rotation": [0.0, 0.0, 0.0, 1.0], "scale": [1.0, 1.0, 1.0],
            },
        },
    })
}

/// Writes the `.meta` of the asset called `name` in `folder` as the editor
/// does, field order included, so that opening the asset does not change it.
pub(crate) fn write_meta(
    folder: &Path,
    name: &str,
    type_uuid: &str,
    parts: Vec<Json>,
) -> std::io::Result<()> {
    let leaf = name.rsplit('/').next().unwrap_or(name);
    let main = meta_entry(asset_id(name), name, leaf, type_uuid);
    write_main_meta(folder, leaf, main, parts)
}

/// Writes the `.meta` of an image that repeats, as a tiling texture has to.
pub(crate) fn write_repeating_meta(folder: &Path, name: &str) -> std::io::Result<()> {
    let leaf = name.rsplit('/').next().unwrap_or(name);
    let mut main = meta_entry(asset_id(name), name, leaf, TYPE_TEXTURE);
    main.insert("repeat", Json::Bool(true));
    write_main_meta(folder, leaf, main, Vec::new())
}

fn write_main_meta(folder: &Path, leaf: &str, main: Json, parts: Vec<Json>) -> std::io::Result<()> {
    let meta = Json::object([("main", main), ("inner", Json::Array(parts))]);
    std::fs::write(folder.join(format!("{leaf}.meta")), meta.pretty())
}

/// The id of the generated asset called `name`.
pub(crate) fn asset_id(name: &str) -> Uuid {
    ids::uuid_v5(&NAMESPACE, name.as_bytes())
}

fn meta_entry(id: Uuid, name: &str, display_name: &str, type_uuid: &str) -> Json {
    Json::object(
        [
            ("id", id.to_string()),
            ("name", name.to_string()),
            ("display_name", display_name.to_string()),
            ("type_uuid", type_uuid.to_string()),
        ]
        .map(|(key, value)| (key, Json::Str(value))),
    )
}
