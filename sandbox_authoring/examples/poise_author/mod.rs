//! PROTOTYPE (#610): what the prototype's scene generators share: the player
//! prefab, and an [`Author`] of scenes lit like the arena.
// Each generator uses its own part of this.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use calyx_engine::component::{
    ColliderShape, ComponentCamera, ComponentCollider, ComponentID, ComponentMesh,
    ComponentRigidBody, ComponentTransform,
};
use calyx_engine::math::Transform;
use calyx_engine::scene::{GameObject, Prefab, Scene, SceneData};
use calyx_engine::utils::{TypeUuid, Uuid};
use nalgebra::UnitQuaternion;
use nalgebra_glm::{vec3, Vec3};
use rapier3d::dynamics::RigidBodyType;
use sandbox::health::ComponentHealth;
use sandbox::poise::abilities::ComponentTankAbilities;
use sandbox::poise::drive::ComponentQuickDrive;
use sandbox::poise::gadgets::ComponentTankGadgets;
use sandbox::poise::guns::ComponentTankGuns;
use sandbox::poise::hud::ComponentPoiseHud;
use sandbox::poise::{tank_collider, ComponentDummyDriver, ComponentKnockout, TANK_COLLIDERS};
use sandbox::projectile::ComponentProjectileTarget;
use sandbox::tank::ComponentTankController;
use serde_json::{json, Value};

const PREFAB_TYPE: &str = "960f1d60-3ad4-4f1d-92d3-cceb0e0623d7";
const SCENE_TYPE: &str = "9946a2e7-e022-447e-8e60-528da548087f";
/// `game/meshes/arena_cube`, a unit cube.
const CUBE_MESH: &str = "4d2d87eb-60b4-4dcc-b3d4-67bc444396c9";
/// `generated/materials/sunny/ground_paving`.
pub const PAVING_MATERIAL_PATH: &str = "generated/materials/sunny/ground_paving";
/// The prototype's tank.
pub const PLAYER_PREFAB: &str = "game/prefabs/poise_player";
const TANK_BODY_PARTS: [&str; 3] = ["Body", "Turret Pivot", "Turret Head"];

pub fn stable(name: &str) -> Uuid {
    let hash = format!("calyx/poise_poc/{name}").bytes().fold(
        0x6c62_272e_07bb_0142_62b8_2175_6295_c58d_u128,
        |hash, byte| {
            (hash ^ u128::from(byte)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b)
        },
    );
    Uuid::from_u128(hash)
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

pub fn asset_id(assets: &Path, name: &str) -> Uuid {
    read(&assets.join(format!("{name}.meta")))["main"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

pub fn write_meta(path: &Path, id: Uuid, name: &str, type_uuid: &str) {
    let display = name.rsplit('/').next().unwrap();
    let meta = json!({
        "main": {
            "id": id,
            "name": name,
            "display_name": display,
            "type_uuid": type_uuid,
        },
        "inner": [],
    });
    std::fs::write(path, serde_json::to_string_pretty(&meta).unwrap()).unwrap();
}

fn transform(position: Vec3, rotation: UnitQuaternion<f32>, scale: Vec3) -> Value {
    json!(ComponentTransform {
        transform: Transform::from_components(position, rotation, scale),
    })
}

fn identity(id: Uuid, name: &str) -> Value {
    json!({ "id": id, "name": name, "visible": true })
}

/// The player prefab, from the tank prefab's objects under fresh ids.
fn player_prefab(assets: &Path) -> Value {
    let tank = read(&assets.join("game/prefabs/tank.cxprefab"));
    let id_type = ComponentID::type_uuid().to_string();
    let transform_type = ComponentTransform::type_uuid().to_string();
    // Every id in the tank prefab maps to a stable new one.
    let ids: BTreeMap<String, String> = tank["data"]["components"]
        .as_object()
        .unwrap()
        .keys()
        .map(|old| (old.clone(), stable(&format!("player/{old}")).to_string()))
        .collect();
    let mut data = tank["data"].clone();
    remap(&mut data, &ids);
    let root = ids[tank["root"].as_str().unwrap()].clone();
    let find = |data: &Value, name: &str| -> String {
        data["components"]
            .as_object()
            .unwrap()
            .iter()
            .find(|(_, components)| components[&id_type]["name"] == name)
            .map(|(id, _)| id.clone())
            .unwrap()
    };
    let tank_id = find(&data, "Tank");
    let components = data["components"].as_object_mut().unwrap();

    // The tank: unscaled, its own rigid body, poise instead of health, the
    // boot and hook, and the prototype HUD.
    let tank_components = components[&tank_id].as_object_mut().unwrap();
    let scale = tank_components[&transform_type]["transform"]["scale"].clone();
    tank_components[&transform_type]["transform"]["scale"] = json!([1.0, 1.0, 1.0]);
    for removed in [
        ComponentHealth::type_uuid(),
        sandbox::spawn::ComponentRespawnState::type_uuid(),
    ] {
        tank_components.remove(&removed.to_string());
    }
    for (type_uuid, component) in [
        (
            ComponentKnockout::type_uuid(),
            json!(ComponentKnockout::default()),
        ),
        (
            ComponentTankAbilities::type_uuid(),
            json!(ComponentTankAbilities::default()),
        ),
        (
            ComponentTankGadgets::type_uuid(),
            json!(ComponentTankGadgets::default()),
        ),
        (
            ComponentQuickDrive::type_uuid(),
            json!(ComponentQuickDrive::default()),
        ),
        (
            ComponentTankGuns::type_uuid(),
            json!(ComponentTankGuns::default()),
        ),
        (
            ComponentPoiseHud::type_uuid(),
            json!(ComponentPoiseHud::default()),
        ),
        (
            ComponentRigidBody::type_uuid(),
            json!(ComponentRigidBody {
                ty: RigidBodyType::KinematicPositionBased,
                mass: 100.0,
                gravity_scale: 1.0,
                can_sleep: false,
            }),
        ),
    ] {
        tank_components.insert(type_uuid.to_string(), component);
    }
    assert!(tank_components.contains_key(&ComponentTankController::type_uuid().to_string()));
    assert!(tank_components.contains_key(&ComponentProjectileTarget::type_uuid().to_string()));

    // The model under a scaled child, and the colliders beside it.
    let model_id = stable("player/Model").to_string();
    let mut model = serde_json::Map::new();
    model.insert(
        id_type.clone(),
        identity(model_id.parse().unwrap(), "Model"),
    );
    model.insert(
        transform_type.clone(),
        json!({
            "transform": {
                "position": [0.0, 0.0, 0.0],
                "rotation": [0.0, 0.0, 0.0, 1.0],
                "scale": scale,
            }
        }),
    );
    components.insert(model_id.clone(), Value::Object(model));
    let mut collider_ids = Vec::new();
    for (name, center, half_extents) in TANK_COLLIDERS {
        let id = stable(&format!("player/{name}"));
        let mut object = serde_json::Map::new();
        object.insert(id_type.clone(), identity(id, name));
        object.insert(
            transform_type.clone(),
            transform(center, UnitQuaternion::identity(), vec3(1.0, 1.0, 1.0)),
        );
        object.insert(
            ComponentCollider::type_uuid().to_string(),
            json!(tank_collider(half_extents)),
        );
        components.insert(id.to_string(), Value::Object(object));
        collider_ids.push(json!(id));
    }
    let hierarchy = data["hierarchy"].as_object_mut().unwrap();
    let model_children = hierarchy.remove(&tank_id).unwrap();
    hierarchy.insert(model_id.clone(), model_children);
    let mut tank_children = vec![json!(model_id)];
    tank_children.extend(collider_ids);
    hierarchy.insert(tank_id.clone(), Value::Array(tank_children));
    json!({ "data": data, "root": root })
}

fn remap(value: &mut Value, ids: &BTreeMap<String, String>) {
    match value {
        Value::String(s) => {
            if let Some(next) = ids.get(s) {
                *s = next.clone();
            }
        }
        Value::Array(values) => values.iter_mut().for_each(|v| remap(v, ids)),
        Value::Object(object) => {
            let old = std::mem::take(object);
            for (key, mut v) in old {
                remap(&mut v, ids);
                object.insert(ids.get(&key).cloned().unwrap_or(key), v);
            }
        }
        _ => {}
    }
}

/// The centre and size of a slab `thickness` deep, its top at `top`, over
/// the rectangle `(x0, x1, z0, z1)`.
pub fn slab_box((x0, x1, z0, z1): (f32, f32, f32, f32), top: f32, thickness: f32) -> (Vec3, Vec3) {
    (
        vec3((x0 + x1) * 0.5, top - thickness * 0.5, (z0 + z1) * 0.5),
        vec3(x1 - x0, thickness, z1 - z0),
    )
}

pub struct Author {
    pub scene: Scene,
    pub assets: PathBuf,
}

impl Author {
    pub fn object(&mut self, name: &str, parent: Option<GameObject>, position: Vec3) -> GameObject {
        let object = self.scene.create(
            Some(ComponentID {
                id: stable(name),
                name: name.into(),
                ..Default::default()
            }),
            parent,
        );
        self.scene
            .set_transform(object, &nalgebra_glm::translation(&position));
        object
    }

    /// A fixed box collider of `size` centred at `center`.
    pub fn solid(
        &mut self,
        parent: GameObject,
        name: &str,
        center: Vec3,
        size: Vec3,
    ) -> GameObject {
        let object = self.object(name, Some(parent), center);
        self.scene.add_component(
            object,
            ComponentRigidBody {
                ty: RigidBodyType::Fixed,
                gravity_scale: 0.0,
                can_sleep: false,
                ..Default::default()
            },
        );
        self.scene.add_component(
            object,
            ComponentCollider {
                shape: ColliderShape::Cuboid {
                    half_extents: size * 0.5,
                },
                friction: 0.8,
                ..Default::default()
            },
        );
        object
    }

    /// A unit cube drawn at `size` with `material`.
    pub fn slab(
        &mut self,
        parent: GameObject,
        name: &str,
        center: Vec3,
        size: Vec3,
        material: Uuid,
    ) {
        let object = self.object(name, Some(parent), center);
        self.scene.set_transform(
            object,
            &Transform::from_components(center, UnitQuaternion::identity(), size).matrix(),
        );
        self.scene.add_component(
            object,
            ComponentMesh {
                mesh: calyx_engine::assets::AssetRef::from_id(CUBE_MESH.parse().unwrap()),
                material: calyx_engine::assets::AssetRef::from_id(material),
                cast_shadows: false,
            },
        );
    }

    /// A linked instance of the prefab at `path` (under the assets), at
    /// `position` turned `yaw` degrees.
    pub fn instance(
        &mut self,
        path: &str,
        name: &str,
        parent: Option<GameObject>,
        position: Vec3,
        yaw: f32,
    ) -> GameObject {
        let source = read(&self.assets.join(format!("{path}.cxprefab")));
        let prefab = Prefab {
            data: serde_json::from_value(source["data"].clone()).unwrap(),
            root: source["root"].as_str().unwrap().parse().unwrap(),
        };
        let (object, dropped) = self
            .scene
            .instantiate_linked_prefab(asset_id(&self.assets, path), &prefab, parent)
            .unwrap();
        assert!(dropped.is_empty(), "{path} dropped components");
        self.scene
            .write_component::<ComponentID, _>(object, |id| id.name = name.into());
        let scale = self.scene.transform(object).scale;
        self.scene.set_transform(
            object,
            &Transform::from_components(
                position,
                UnitQuaternion::from_euler_angles(0.0, yaw.to_radians(), 0.0),
                scale,
            )
            .matrix(),
        );
        object
    }

    /// A kit prop with the solids the arena gives it.
    pub fn prop(&mut self, parent: GameObject, model: &str, name: &str, x: f32, z: f32, yaw: f32) {
        let root = self.instance(
            &format!("generated/prefabs/sunny/{model}"),
            name,
            Some(parent),
            vec3(x, 0.0, z),
            yaw,
        );
        let bounds = |y, w, h, d| (vec3(0.0, y, 0.0), vec3(w, h, d));
        let solids = match model {
            "wall_long" => vec![bounds(0.8, 4.0, 1.6, 1.2)],
            "wall_short" => vec![bounds(0.8, 2.0, 1.6, 1.2)],
            "barrier_hazard" | "barrier_plain" => vec![bounds(0.5, 2.5, 1.0, 1.1)],
            "crate_framed" => vec![bounds(0.55, 1.1, 1.1, 1.1)],
            "crate_large" => vec![bounds(0.825, 1.65, 1.65, 1.65)],
            "sandbag_stack" => vec![bounds(0.63, 1.94, 1.27, 0.5)],
            other => panic!("no solids for {other}"),
        };
        for (i, (center, size)) in solids.into_iter().enumerate() {
            self.solid(root, &format!("{name} solid {i}"), center, size);
        }
    }

    /// Has `tank`, an instance of the player prefab, play for `team`.
    pub fn enlist(&mut self, tank: GameObject, team: u32) {
        let body = self.part(tank, "Tank");
        self.scene
            .write_component::<ComponentKnockout, _>(body, |knockout| knockout.team = team);
    }

    /// The object called `name` inside `instance`.
    pub fn part(&self, instance: GameObject, name: &str) -> GameObject {
        self.scene
            .descendants(instance)
            .find(|&object| self.scene.name(object) == name)
            .unwrap_or_else(|| panic!("no {name}"))
    }

    /// Hands `tank`, an instance of the player prefab, to a bot on `team`,
    /// painted with `material`.
    pub fn crew(
        &mut self,
        tank: GameObject,
        team: u32,
        material: &str,
        driver: ComponentDummyDriver,
    ) {
        self.enlist(tank, team);
        let body = self.part(tank, "Tank");
        self.scene.add_component(body, driver);
        // A little slower than the player.
        self.scene
            .write_component::<ComponentQuickDrive, _>(body, |drive| drive.speed = 9.0);
        let camera = self.part(tank, "Camera");
        self.scene
            .set_component_enabled::<ComponentCamera>(camera, false);
        let crosshair = self.part(tank, "Crosshair");
        self.scene
            .write_component::<ComponentID, _>(crosshair, |id| id.visible = false);
        let material = asset_id(&self.assets, material);
        for part in TANK_BODY_PARTS {
            let part = self.part(tank, part);
            self.scene
                .write_component::<ComponentMesh, _>(part, |mesh| {
                    mesh.material = calyx_engine::assets::AssetRef::from_id(material);
                });
        }
    }

    /// Writes the scene to `name` under the assets, its id made from `id`.
    pub fn save(&self, name: &str, id: &str) {
        let path = self.assets.join(format!("{name}.cxscene"));
        let data = SceneData::from(&self.scene);
        std::fs::write(&path, serde_json::to_string_pretty(&data).unwrap()).unwrap();
        write_meta(&path.with_extension("meta"), stable(id), name, SCENE_TYPE);
        println!(
            "Authored {} ({} objects)",
            path.display(),
            data.components.len()
        );
    }

    /// Writes the player prefab, and returns the assets folder and the
    /// registries to load scenes with.
    fn prepare() -> (PathBuf, calyx_engine::registries::Registries) {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../sandbox");
        let assets = root.join("assets");

        // The player prefab.
        let prefab_path = assets.join(format!("{PLAYER_PREFAB}.cxprefab"));
        std::fs::write(
            &prefab_path,
            serde_json::to_string_pretty(&player_prefab(&assets)).unwrap(),
        )
        .unwrap();
        write_meta(
            &prefab_path.with_extension("meta"),
            stable("prefab"),
            PLAYER_PREFAB,
            PREFAB_TYPE,
        );

        let registries = calyx_engine::test_support::test_registries_with_assets(Vec::new());
        registries.reload_types(|types| sandbox::plugin_main(types));
        (assets, registries)
    }

    /// Writes the player prefab, and starts from a copy of the arena scene.
    pub fn with_arena() -> Self {
        let (assets, registries) = Self::prepare();
        let text = std::fs::read_to_string(assets.join("game/scenes/arena.cxscene")).unwrap();
        let (scene, dropped) = Scene::load(&registries, serde_json::from_str(&text).unwrap());
        assert!(dropped.is_empty(), "the arena dropped components");
        Author { scene, assets }
    }

    /// Writes the player prefab, and starts a scene with the arena's sky,
    /// sun and post-processing.
    pub fn with_rig() -> Self {
        let (assets, registries) = Self::prepare();
        // The arena's sun, sky and post-processing, without fog of war: the
        // prototype has no sides to hide from each other.
        let arena = read(&assets.join("game/scenes/arena.cxscene"));
        let id_type = ComponentID::type_uuid().to_string();
        let fog_of_war = calyx_engine::component::ComponentFogOfWar::type_uuid().to_string();
        let mut rig = SceneData::default();
        for object in arena["components"].as_object().unwrap().values() {
            let object_name = object[&id_type]["name"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            if !["Sky", "Sun", "Post Process"].contains(&object_name.as_str()) {
                continue;
            }
            let new_id = stable(&object_name);
            let mut components: BTreeMap<Uuid, Value> =
                serde_json::from_value(object.clone()).unwrap();
            components.insert(id_type.parse().unwrap(), identity(new_id, &object_name));
            components.remove(&fog_of_war.parse().unwrap());
            rig.components.insert(new_id, components);
            rig.roots.push(new_id);
        }
        assert_eq!(rig.roots.len(), 3, "the arena's rig");
        let (scene, dropped) = Scene::load(&registries, rig);
        assert!(dropped.is_empty(), "the rig dropped components");
        Author { scene, assets }
    }
}
