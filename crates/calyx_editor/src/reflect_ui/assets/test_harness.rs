//! Drives the inspectors of assets through a headless egui context with a simulated
//! pointer, and finds their widgets through the AccessKit tree.

use calyx_engine::registries::Registries;
use egui::accesskit::Role;
use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Ui, Vec2};

use crate::reflect_ui::inspector_registry::InspectorRegistry;

const SCREEN: Vec2 = Vec2::new(800.0, 600.0);

/// One widget in the last frame's AccessKit tree.
#[derive(Clone, Debug)]
pub(crate) struct WidgetNode {
    pub role: Role,
    pub label: Option<String>,
    /// The widget's text value, such as a dropdown's selected option.
    pub value: Option<String>,
    pub rect: Rect,
}

pub(crate) struct AssetInspectorHarness {
    pub registries: Registries,
    ctx: egui::Context,
    time: f64,
    events: Vec<Event>,
    nodes: Vec<WidgetNode>,
}

/// Draws one frame of an inspector and returns whether it changed something.
pub(crate) type Draw<'a> = dyn FnMut(&mut Ui) -> bool + 'a;

impl AssetInspectorHarness {
    pub fn new() -> Self {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        Self {
            registries: calyx_engine::test_support::test_registries_with_assets(Vec::new()),
            ctx,
            time: 0.0,
            events: Vec::new(),
            nodes: Vec::new(),
        }
    }

    /// The inspectors registered for the harness's types.
    pub fn inspector_registry(&self) -> InspectorRegistry {
        InspectorRegistry::new(&self.registries.types())
    }

    /// Runs one frame with the queued input.
    fn frame(&mut self, draw: &mut Draw) -> bool {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SCREEN)),
            time: Some(self.time),
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        self.time += 1.0 / 60.0;
        let mut changed = false;
        let output = self.ctx.run(input, |egui_ctx| {
            egui::CentralPanel::default().show(egui_ctx, |ui| {
                re_ui::list_item::list_item_scope(ui, "inspector_test", |ui| {
                    changed = draw(ui);
                });
            });
        });
        if let Some(update) = output.platform_output.accesskit_update {
            let mut nodes = update
                .nodes
                .iter()
                .filter_map(|(_, node)| {
                    let bounds = node.bounds()?;
                    Some(WidgetNode {
                        role: node.role(),
                        label: node.label().map(str::to_owned),
                        value: node.value().map(str::to_owned),
                        rect: Rect::from_min_max(
                            Pos2::new(bounds.x0 as f32, bounds.y0 as f32),
                            Pos2::new(bounds.x1 as f32, bounds.y1 as f32),
                        ),
                    })
                })
                .collect::<Vec<_>>();
            nodes.sort_by(|a, b| {
                (a.rect.min.y, a.rect.min.x)
                    .partial_cmp(&(b.rect.min.y, b.rect.min.x))
                    .unwrap()
            });
            self.nodes = nodes;
        }
        changed
    }

    /// Runs `count` frames without input and returns whether one changed something.
    pub fn idle(&mut self, count: usize, draw: &mut Draw) -> bool {
        (0..count).fold(false, |changed, _| changed | self.frame(draw))
    }

    /// Every widget of the last frame, top to bottom, left to right.
    pub fn nodes(&self) -> &[WidgetNode] {
        &self.nodes
    }

    /// The widgets with `role` in the last frame.
    pub fn widgets(&self, role: Role) -> Vec<WidgetNode> {
        let nodes = self.nodes.iter();
        nodes.filter(|node| node.role == role).cloned().collect()
    }

    /// The `index`th widget with `role` in the last frame.
    pub fn widget(&self, role: Role, index: usize) -> Pos2 {
        let widgets = self.widgets(role);
        widgets
            .get(index)
            .unwrap_or_else(|| panic!("no {role:?} widget {index} in {:#?}", self.nodes))
            .rect
            .center()
    }

    /// The widget with `role` whose label is `label` in the last frame.
    pub fn labelled(&self, role: Role, label: &str) -> Pos2 {
        self.nodes
            .iter()
            .find(|node| node.role == role && node.label.as_deref() == Some(label))
            .unwrap_or_else(|| panic!("no {role:?} widget labelled {label} in {:#?}", self.nodes))
            .rect
            .center()
    }

    /// Clicks at `pos` and returns whether that changed something.
    pub fn click(&mut self, pos: Pos2, draw: &mut Draw) -> bool {
        self.events.push(Event::PointerMoved(pos));
        let mut changed = self.frame(draw);
        for pressed in [true, false] {
            self.events.push(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            changed |= self.frame(draw);
        }
        changed | self.idle(2, draw)
    }
}
