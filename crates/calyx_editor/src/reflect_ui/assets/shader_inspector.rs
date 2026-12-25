use crate::asset_open::{AssetOpenOutcome, AssetOpener, ReflectAssetOpener};
use crate::reflect_ui::asset_inspector::{
    AssetInspector, AssetInspectorAction, AssetMenuItem, ReflectAssetInspector,
};
use crate::session::EditorSession;
use crate::task_id::TaskId;
use calyx_engine::assets::material::Material;
use calyx_engine::{
    reflect::{Reflect, ReflectDefault},
    render::Shader,
    utils::TypeUuid,
};
use std::io::BufWriter;
use uuid::Uuid;

#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, AssetInspector, AssetOpener)]
pub struct ShaderInspector;

/// A shader is WGSL text, so it opens in the OS default app for its file.
impl AssetOpener for ShaderInspector {
    fn target_type_uuid(&self) -> Uuid {
        Shader::type_uuid()
    }

    fn open_unavailable_reason(
        &self,
        session: &EditorSession,
        _asset_id: Uuid,
    ) -> Option<&'static str> {
        session.headless.then_some(
            "a shader opens in the default app of the desktop, which a headless editor leaves alone",
        )
    }

    fn open(&self, session: &mut EditorSession, asset_id: Uuid) -> AssetOpenOutcome {
        let path = session
            .game
            .registries
            .assets()
            .asset_meta_from_id(asset_id)
            .and_then(|meta| meta.path);
        let Some(path) = path else {
            let reason = format!("shader {asset_id} has no file to open");
            log::error!("Failed to open {reason}");
            return AssetOpenOutcome::Refused(reason);
        };
        match open::that_detached(&path) {
            Ok(()) => {
                log::info!("Opened shader {} in the default app", path.display());
                AssetOpenOutcome::Opened
            }
            Err(error) => {
                let reason = format!("shader {} in the default app: {error}", path.display());
                log::error!("Failed to open {reason}");
                AssetOpenOutcome::Refused(reason)
            }
        }
    }
}

impl AssetInspector for ShaderInspector {
    fn target_type_uuid(&self) -> Uuid {
        Shader::type_uuid()
    }

    fn menu_items(&self, _session: &EditorSession, asset_id: Uuid) -> Vec<AssetMenuItem> {
        vec![AssetMenuItem {
            label: "Create Material",
            unavailable: None,
            action: AssetInspectorAction::CreateMaterial(asset_id),
        }]
    }
}

impl ShaderInspector {
    /// Asks for a file and writes a material with the shader to it.
    pub fn create_material(session: &mut EditorSession, asset_id: Uuid) {
        let Ok(asset) = session.game.registries.assets().load_dyn_by_id(asset_id) else {
            return;
        };
        let Some(shader) = asset.try_downcast::<Shader>() else {
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("material.cxmat")
            .add_filter("cxmat", &["cxmat"])
            .save_file()
        else {
            return;
        };
        let Ok(file) = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(path)
        else {
            return;
        };
        let assets = session.game.registries.clone();
        session
            .background
            .write()
            .execute(TaskId::CreateMaterial, move || {
                let material = Material::from_shader(&assets, shader);
                let writer = BufWriter::new(file);
                let _ = serde_json::to_writer_pretty(writer, &material);
            });
    }
}
