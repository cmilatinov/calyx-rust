//! What a developer turned down in the running game to see what it costs. The renderer
//! applies it on top of the scene's settings, and nothing saves it.

use crate::ui::{
    auto_grid, button, checkbox, column, radio_button, row, text, AlignItems, EdgeInsets, Element,
    Theme, UiColor, UiFrame, UiLength,
};
use uuid::Uuid;

/// The render scales on offer, in percent of the window's width and height.
const SCALES: [u32; 3] = [100, 75, 50];

const SCALE: &str = "switches/scale/";
const SHADOWS: &str = "switches/shadows";
const EFFECT: &str = "switches/effect/";
const RESET: &str = "switches/reset";

/// The color of the texts that say the game does not render as its scene asks.
const CHANGED: UiColor = UiColor::rgba(242, 178, 74, 255);

const TITLE_HEIGHT: f32 = 28.0;
const LINE_HEIGHT: f32 = 22.0;
/// The least width of a column of effects, which fits the longest name of the engine's.
const EFFECT_WIDTH: f32 = 140.0;

/// A post-process effect that the scene has active in the view.
pub(super) struct ViewEffect {
    pub id: Uuid,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct RenderSwitches {
    /// One of [`SCALES`].
    scale_percent: u32,
    pub shadows: bool,
    /// The type ids of the effects that stay off, also while no scene uses them.
    pub effects_off: Vec<Uuid>,
}

impl Default for RenderSwitches {
    fn default() -> Self {
        Self {
            scale_percent: 100,
            shadows: true,
            effects_off: Vec::new(),
        }
    }
}

impl RenderSwitches {
    /// The size at which the game renders in a window of the size `window`, in pixels.
    pub fn render_size(&self, window: (u32, u32)) -> (u32, u32) {
        let scaled = |pixels: u32| (pixels * self.scale_percent).div_ceil(100);
        (scaled(window.0), scaled(window.1))
    }

    fn is_changed(&self) -> bool {
        *self != Self::default()
    }

    /// What is turned down, or `None` when nothing is.
    pub fn note(&self, theme: &Theme) -> Option<Element> {
        let scale = (self.scale_percent != 100)
            .then(|| format!("render scale {} percent", self.scale_percent));
        let shadows = (!self.shadows).then(|| "shadows off".to_owned());
        let effects = match self.effects_off.len() {
            0 => None,
            1 => Some("1 effect off".to_owned()),
            count => Some(format!("{count} effects off")),
        };
        let changes: Vec<_> = [scale, shadows, effects].into_iter().flatten().collect();
        (!changes.is_empty()).then(|| {
            text(format!("Switched: {}", changes.join(", ")))
                .text_style(theme.text.caption.colored(CHANGED))
                .text_wrap(true)
                .width(UiLength::Fill)
        })
    }

    /// The switches, with one for each of `effects`.
    pub fn element(&self, theme: &Theme, effects: &[ViewEffect]) -> Element {
        let (title, color) = if self.is_changed() {
            ("Switches (changed)", CHANGED)
        } else {
            ("Switches", theme.text.body.color)
        };
        let title = row()
            .width(UiLength::Fill)
            .height(UiLength::Px(TITLE_HEIGHT))
            .align_items(AlignItems::Center)
            .children([
                text(title)
                    .text_style(theme.text.body.colored(color))
                    .font(theme.text.title.font)
                    .width(UiLength::Fill),
                button("Reset all")
                    .id(RESET)
                    .disabled(!self.is_changed())
                    .height(UiLength::Px(TITLE_HEIGHT))
                    .padding(EdgeInsets::symmetric(theme.spacing.lg, 0.0)),
            ]);
        let scales = SCALES.map(|percent| {
            radio_button(format!("{percent}%"), self.scale_percent == percent)
                .id(format!("{SCALE}{percent}"))
        });
        let line = row()
            .width(UiLength::Fill)
            .height(UiLength::Px(LINE_HEIGHT))
            .gap(theme.spacing.lg)
            .align_items(AlignItems::Center)
            .child(text("Render scale"))
            .children(scales)
            .child(checkbox("Shadows", self.shadows).id(SHADOWS));
        let effects = effects.iter().map(|ViewEffect { id, name }| {
            checkbox(name, !self.effects_off.contains(id))
                .id(format!("{EFFECT}{id}"))
                .height(UiLength::Px(LINE_HEIGHT))
        });
        column()
            .width(UiLength::Fill)
            .flex_shrink(0.0)
            .margin(EdgeInsets {
                top: theme.spacing.md,
                ..EdgeInsets::ZERO
            })
            .children([title, line])
            .child(
                auto_grid(EFFECT_WIDTH)
                    .width(UiLength::Fill)
                    .gap(theme.spacing.md)
                    .children(effects),
            )
    }

    /// How high [`Self::element`] is with `effects` in a place `width` wide.
    pub fn height(&self, theme: &Theme, effects: &[ViewEffect], width: f32) -> f32 {
        let gap = theme.spacing.md;
        let columns = ((width + gap) / (EFFECT_WIDTH + gap)).max(1.0) as usize;
        let lines = 1 + effects.len().div_ceil(columns);
        theme.spacing.md + TITLE_HEIGHT + lines as f32 * LINE_HEIGHT
    }

    /// Carries out what the user did in `frame`, which showed the switches.
    pub fn update(&mut self, frame: &UiFrame) {
        for id in frame.clicked_ids() {
            let id = id.as_str();
            if id == RESET {
                *self = Self::default();
            } else if id == SHADOWS {
                self.shadows = !self.shadows;
            } else if let Some(percent) = id.strip_prefix(SCALE) {
                self.scale_percent = percent.parse().unwrap_or(100);
            } else if let Some(Ok(effect)) = id.strip_prefix(EFFECT).map(Uuid::parse_str) {
                match self.effects_off.iter().position(|off| *off == effect) {
                    Some(index) => {
                        self.effects_off.remove(index);
                    }
                    None => self.effects_off.push(effect),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
