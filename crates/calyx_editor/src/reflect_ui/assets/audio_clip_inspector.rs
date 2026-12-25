use std::time::Duration;

use calyx_engine::assets::audio_clip::AudioClip;
use calyx_engine::assets::BackgroundLoad;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::reflect_ui::asset_inspector::{
    AssetInspector, AssetInspectorContext, ReflectAssetInspector,
};
use crate::reflect_ui::inspector_ui::InspectorUi;

/// Shows what an [`AudioClip`]'s file holds, and plays it.
#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, AssetInspector)]
pub struct AudioClipInspector;

impl AssetInspector for AudioClipInspector {
    fn target_type_uuid(&self) -> Uuid {
        AudioClip::type_uuid()
    }

    fn show(&self, ui: &mut InspectorUi, ctx: &AssetInspectorContext) {
        let assets = ctx.game.registries.assets();
        // It keeps a failure, so a broken file is not read again every frame.
        let clip = match assets.load_by_id_in_background(ctx.asset_id) {
            BackgroundLoad::Loaded(clip) => clip,
            BackgroundLoad::Loading => {
                ui.note("Loading...");
                return;
            }
            BackgroundLoad::Failed(error) => {
                ui.note(&format!("The file does not play: {error}"));
                return;
            }
        };
        let plays = ctx.game.audio.previewed() == Some(ctx.asset_id);
        if Self::show_clip(ui, &clip.read(), plays) {
            ctx.audio_preview.set(Some(ctx.asset_id));
        }
    }
}

impl AudioClipInspector {
    /// `plays` is whether the clip is heard now. Returns whether it should be.
    fn show_clip(ui: &mut InspectorUi, clip: &AudioClip, plays: bool) -> bool {
        let mut row = |name: &str, value: String| ui.named(name, |ui| ui.note(&value));
        row("Duration", duration_label(clip.duration()));
        let channels = match clip.channels() {
            1 => "Mono".into(),
            2 => "Stereo".into(),
            channels => channels.to_string(),
        };
        row("Channels", channels);
        row("Sample rate", format!("{} Hz", clip.sample_rate()));
        let label = if plays { "Stop" } else { "Play" };
        plays != ui.value("play", label, |ui| ui.button(label))
    }
}

fn duration_label(duration: Duration) -> String {
    let hundredths = (duration.as_secs_f64() * 100.0).round() as u64;
    let (minutes, seconds) = (hundredths / 6000, hundredths % 6000);
    if minutes == 0 {
        format!("{}.{:02} s", seconds / 100, seconds % 100)
    } else {
        format!("{minutes}:{:02}", seconds / 100)
    }
}

#[cfg(test)]
mod tests;
