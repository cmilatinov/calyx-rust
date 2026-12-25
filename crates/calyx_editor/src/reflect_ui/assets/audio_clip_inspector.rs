use std::time::Duration;

use calyx_engine::assets::audio_clip::AudioClip;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::utils::TypeUuid;
use egui::Ui;
use uuid::Uuid;

use crate::reflect_ui::asset_inspector::{
    AssetInspector, AssetInspectorContext, ReflectAssetInspector,
};
use crate::reflect_ui::widgets::Widgets;

/// Shows what an [`AudioClip`]'s file holds, and plays it.
#[derive(Default, Clone, TypeUuid, Reflect)]
#[reflect(Default, AssetInspector)]
pub struct AudioClipInspector;

impl AssetInspector for AudioClipInspector {
    fn target_type_uuid(&self) -> Uuid {
        AudioClip::type_uuid()
    }

    fn show_inspector(&self, ui: &mut Ui, ctx: &AssetInspectorContext) {
        let clip = match ctx.game.registries.assets().load_by_id(ctx.asset_id) {
            Ok(clip) => clip,
            Err(error) => {
                ui.label(format!("The file does not play: {error}"));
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
    fn show_clip(ui: &mut Ui, clip: &AudioClip, plays: bool) -> bool {
        let row = |ui: &mut Ui, name: &str, value: String| {
            Widgets::inspector_prop_value(ui, name, |ui, _| {
                ui.label(value);
            });
        };
        row(ui, "Duration", duration_label(clip.duration()));
        let channels = match clip.channels() {
            1 => "Mono".into(),
            2 => "Stereo".into(),
            channels => channels.to_string(),
        };
        row(ui, "Channels", channels);
        row(ui, "Sample rate", format!("{} Hz", clip.sample_rate()));
        let clicked = ui.button(if plays { "Stop" } else { "Play" }).clicked();
        plays != clicked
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
