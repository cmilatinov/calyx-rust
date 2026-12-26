//! The `import` command: adds the props `model` made to the project as
//! prefabs. It only writes files, which an open editor notices.
//!
//! Every id comes from the asset's name, so importing a prop again keeps the
//! references to it.

use std::io::Write;
use std::path::{Path, PathBuf};

use calyx_authoring::json::Json;
use calyx_authoring::{ids, TYPE_MATERIAL, TYPE_MESH, TYPE_PREFAB, TYPE_TEXTURE};
use calyx_engine::assets::animation::Animation;
use calyx_engine::assets::animation_graph::AnimationGraph;
use calyx_engine::component::{
    ComponentAnimator, ComponentBone, ComponentCollider, ComponentID, ComponentMesh,
    ComponentSkinnedMesh, ComponentTransform,
};
use calyx_engine::utils::{uuid_from_str, TypeUuid};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::glb::{Bone, Glb};
use crate::mesh::{CLIPS, TEXTURES};
use crate::model::{Files, Made};
use crate::project::{AssetFile, Collider, Project, ASSET_PREFIX};

/// The namespace of the ids of generated assets and their objects.
pub(crate) const NAMESPACE: Uuid = Uuid::from_u128(0x5b0d8a52_3f0e_4a57_9d0f_27c1be64a390);

/// What the names of a person's bone objects start with, for their ids.
const BONE: &str = "bone";

/// Writes a prefab with a collider for the prop of every asset file. That of a
/// person stands, and walks while its animator's parameter `walking` is set.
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
        let skeleton = asset
            .person
            .then(|| {
                let glb = std::fs::read(&files.glb).map_err(|err| err.to_string())?;
                Glb::read(&glb)?.root_bone()
            })
            .transpose()
            .map_err(|err| format!("{name}: {err}; run `calyx_gen model`"))?;
        props.push((
            name,
            folder,
            files.leaf,
            collider,
            made.report.size,
            skeleton,
        ));
    }
    for (name, folder, leaf, collider, size, skeleton) in &props {
        let prefab_name = format!("{ASSET_PREFIX}/{name}/{leaf}");
        let model_name = format!("{prefab_name}_mesh");
        let part = |part: &str| part_id(&model_name, part);
        let mesh = format!("{leaf}_LOD0");
        let mut parts = vec![
            part_entry(&model_name, &mesh, TYPE_MESH),
            part_entry(&model_name, leaf, TYPE_MATERIAL),
        ];
        for texture in TEXTURES {
            let texture = format!("{leaf}_{texture}");
            parts.push(part_entry(&model_name, &texture, TYPE_TEXTURE));
        }
        let mut root = Object::new("root", leaf);
        root.mesh = Some((part(&mesh), part(leaf)));
        match collider {
            _ if skeleton.is_some() => {}
            Collider::Hull => {
                let mesh = part(&mesh).to_string();
                root.collider = Some(json!({ "ConvexHull": { "mesh": mesh } }));
            }
            // A box is centered on its object, and the prop's origin is its base.
            Collider::Box => {
                let half = size.map(|side| side / 2.0);
                let mut object = Object::new("collider", "Collider");
                object.position = [0.0, half[1], 0.0];
                object.collider = Some(cuboid(half));
                root.children.push(object);
            }
        }
        let mut written = Ok(());
        if let Some(skeleton) = skeleton {
            parts
                .extend(CLIPS.map(|clip| {
                    part_entry(&model_name, clip, &Animation::type_uuid().to_string())
                }));
            let graph_name = format!("{prefab_name}_moves");
            written = write_graph(folder, &graph_name, CLIPS.map(part));
            root.animator = Some(asset_id(&graph_name));
            root.children.push(standing_collider(size[1]));
            root.children.push(bone_object(skeleton));
        }
        written
            .and_then(|()| write_meta(folder, &model_name, TYPE_PREFAB, parts))
            .and_then(|()| write_prefab(folder, &prefab_name, &root))
            .map_err(|err| format!("cannot write the prefab of {name}: {err}"))?;
        let _ = writeln!(out, "{name}: {leaf}.cxprefab in {}", folder.display());
    }
    Ok(())
}

/// A capsule around a standing person `height` meters high. The arms of the mesh
/// are stretched out, so its size is not that of the person.
fn standing_collider(height: f64) -> Object {
    let radius = height / 6.0;
    let mut object = Object::new("collider", "Collider");
    object.position = [0.0, height / 2.0, 0.0];
    object.collider = Some(json!({ "Capsule": {
        "orientation": "Y", "height": height - 2.0 * radius, "radius": radius,
    } }));
    object
}

/// The object of a bone and of all that it holds. The animator finds them by
/// name.
fn bone_object(bone: &Bone) -> Object {
    let mut object = Object::new(&format!("{BONE}/{}", bone.name), &bone.name);
    object.position = bone.position;
    object.rotation = bone.rotation;
    object.is_bone = true;
    object.children = bone.children.iter().map(bone_object).collect();
    object
}

/// Writes the animation graph called `name`: standing, and walking while the
/// parameter `walking` is set.
fn write_graph(folder: &Path, name: &str, clips: [Uuid; 2]) -> std::io::Result<()> {
    let id = |part: &str| asset_id(&format!("{name}/{part}")).to_string();
    let state = |index: usize| {
        json!({
            "id": id(CLIPS[index]),
            "name": CLIPS[index],
            "motion": { "AnimationClip": { "speed": 1.0, "animation": clips[index].to_string() } },
            "position": { "x": 220.0 * index as f64, "y": 0.0 },
        })
    };
    let change = |from: usize, to: usize, walking: &str| {
        let name = format!("{} to {}", CLIPS[from], CLIPS[to]);
        json!([from, to, {
            "id": id(&name),
            "name": name,
            "has_exit_time": false,
            "exit_time": 0.0,
            "duration": 0.25,
            "conditions": [{ "parameter": id("walking"), "condition": { "Bool": walking } }],
        }])
    };
    let graph = json!({
        "graph": {
            "nodes": [state(0), state(1)],
            "node_holes": [],
            "edge_property": "directed",
            "edges": [change(0, 1, "True"), change(1, 0, "False")],
        },
        "parameters": [{ "id": id("walking"), "name": "walking", "value": { "Bool": false } }],
        "start_node": id(CLIPS[0]),
    });
    let text = serde_json::to_string_pretty(&graph).expect("JSON values serialize");
    let leaf = name.rsplit('/').next().unwrap_or(name);
    std::fs::write(folder.join(format!("{leaf}.cxanim")), text)?;
    write_meta(
        folder,
        name,
        &AnimationGraph::type_uuid().to_string(),
        Vec::new(),
    )
}

/// One object of a prefab, with those it holds.
pub(crate) struct Object {
    /// Tells it apart from the prefab's other objects, for its id.
    key: String,
    name: String,
    pub position: [f64; 3],
    rotation: [f64; 4],
    /// A mesh and its material.
    pub mesh: Option<(Uuid, Uuid)>,
    /// The animation graph that moves the mesh with the bones below.
    animator: Option<Uuid>,
    is_bone: bool,
    /// The shape of its collider.
    pub collider: Option<Value>,
    pub children: Vec<Object>,
}

impl Object {
    pub fn new(key: &str, name: &str) -> Self {
        Self {
            key: key.to_string(),
            name: name.to_string(),
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            mesh: None,
            animator: None,
            is_bone: false,
            collider: None,
            children: Vec::new(),
        }
    }

    fn id(&self, prefab: &str) -> String {
        let name = format!("{prefab}/objects/{}", self.key);
        ids::uuid_v5(&NAMESPACE, name.as_bytes()).to_string()
    }

    fn components(&self, prefab: &str) -> Value {
        let mut components = json!({
            ComponentID::type_uuid().to_string(): {
                "id": self.id(prefab), "name": self.name, "visible": true,
            },
            ComponentTransform::type_uuid().to_string(): {
                "transform": {
                    "position": self.position,
                    "rotation": self.rotation,
                    "scale": [1.0, 1.0, 1.0],
                },
            },
        });
        if let Some((mesh, material)) = self.mesh {
            let mut fields = json!({ "mesh": mesh.to_string(), "material": material.to_string() });
            let mut component = ComponentMesh::type_uuid();
            if let Some(graph) = self.animator {
                fields["root_bone"] = self.id(prefab).into();
                component = ComponentSkinnedMesh::type_uuid();
                components[ComponentAnimator::type_uuid().to_string()] =
                    json!({ "animation_graph": graph.to_string() });
            }
            components[component.to_string()] = fields;
        }
        if self.is_bone {
            components[ComponentBone::type_uuid().to_string()] = json!({ "name": self.name });
        }
        if let Some(shape) = &self.collider {
            components[ComponentCollider::type_uuid().to_string()] = json!({ "shape": shape });
        }
        components
    }

    /// Adds it and what it holds to the objects and the hierarchy of `prefab`.
    fn write(
        &self,
        prefab: &str,
        objects: &mut Map<String, Value>,
        hierarchy: &mut Map<String, Value>,
    ) {
        objects.insert(self.id(prefab), self.components(prefab));
        let children: Vec<_> = self.children.iter().map(|child| child.id(prefab)).collect();
        hierarchy.insert(self.id(prefab), children.into());
        for child in &self.children {
            child.write(prefab, objects, hierarchy);
        }
    }
}

/// The collider shape of a box of twice the size `half`, around its object.
pub(crate) fn cuboid(half: [f64; 3]) -> Value {
    json!({ "Cuboid": { "half_extents": half } })
}

/// Writes the prefab asset called `name` to `folder`, with its `.meta`.
pub(crate) fn write_prefab(folder: &Path, name: &str, root: &Object) -> std::io::Result<()> {
    let (mut objects, mut hierarchy) = (Map::new(), Map::new());
    root.write(name, &mut objects, &mut hierarchy);
    let root = root.id(name);
    let prefab = json!({
        "root": root,
        "data": {
            "components": objects,
            "hierarchy": hierarchy,
            "roots": [root],
        },
    });
    let text = serde_json::to_string_pretty(&prefab).expect("JSON values serialize");
    let leaf = name.rsplit('/').next().unwrap_or(name);
    std::fs::write(folder.join(format!("{leaf}.cxprefab")), text)?;
    write_meta(folder, name, TYPE_PREFAB, Vec::new())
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

/// The id the importer gives the part called `part` of the model `model`.
pub(crate) fn part_id(model: &str, part: &str) -> Uuid {
    uuid_from_str(&format!("{model}/{part}"))
}

/// A part of a model, for the model's `.meta`.
pub(crate) fn part_entry(model: &str, part: &str, type_uuid: &str) -> Json {
    meta_entry(part_id(model, part), part, part, type_uuid)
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
