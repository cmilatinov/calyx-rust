//! What the asset authoring tools (`calyx_model_gen`, `calyx_unity_import` and
//! `calyx_gen`) share: name-based ids ([`ids`]), running a Blender script headless
//! ([`blender`]), an ordered JSON writer ([`json`]), the folder of downloaded tools
//! ([`tools`]) and the asset type UUIDs a `.meta` names, which the engine owns.

pub mod blender;
pub mod ids;
pub mod json;
pub mod tools;

pub use calyx_engine::constants::{
    TYPE_MATERIAL, TYPE_MESH, TYPE_PREFAB, TYPE_SCENE, TYPE_TEXTURE,
};
