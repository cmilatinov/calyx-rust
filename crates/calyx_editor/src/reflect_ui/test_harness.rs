//! Drives inspectors through the runtime of the UI library with simulated pointer and
//! keyboard input, and finds their fields by id.

use calyx_engine::component::ComponentTransform;
use calyx_engine::reflect::TypeInfo;
use calyx_engine::registries::Registries;
use calyx_engine::scene::Scene;
use calyx_engine::ui::{
    column, standalone_ui_context, FocusRequest, LayoutNode, PaintCommand, ScrollArea, UiContext,
    UiFrame, UiInput, UiKey, UiKeyboardEvent, UiLength, UiPoint, UiRect, UiRuntime, UiSize,
};
use calyx_engine::utils::TypeUuid;

use super::inspector_registry::InspectorRegistry;
use super::inspector_ui::{InspectorUi, InspectorView};
use super::type_inspector::{InspectorContext, InspectorResponse};
use crate::selection::Selection;
use crate::ui::theme::theme;

/// What the ids of the harness's elements start with.
pub(crate) const OWNER: &str = "inspector/object";

pub(crate) struct InspectorHarness {
    pub registries: Registries,
    pub scene: Scene,
    /// The reflected struct the shown value's attributes come from.
    pub type_info: uuid::Uuid,
    pub view: InspectorView,
    /// How large the inspector is. It scrolls when its fields need more.
    pub size: UiSize,
    ui: UiContext,
    runtime: UiRuntime,
    input: UiInput,
    frame: Option<UiFrame>,
}

/// Shows an inspector, once to build it and once to read what the user did.
pub(crate) type Show<'a> = dyn FnMut(&mut InspectorUi, &InspectorContext) + 'a;

impl InspectorHarness {
    pub fn new() -> Self {
        let registries = calyx_engine::test_support::test_registries_with_assets(Vec::new());
        let mut scene = registries.scene();
        scene.create(None, None);
        Self {
            registries,
            scene,
            type_info: ComponentTransform::type_uuid(),
            view: InspectorView::default(),
            size: UiSize::new(360.0, 2000.0),
            ui: standalone_ui_context(),
            runtime: UiRuntime::default(),
            input: UiInput::default(),
            frame: None,
        }
    }

    /// The inspectors registered for the harness's types.
    pub fn inspector_registry(&self) -> InspectorRegistry {
        InspectorRegistry::new(&self.registries.types())
    }

    /// Runs one frame with the input at hand and returns what `show` reported.
    pub fn frame(&mut self, show: &mut Show) -> InspectorResponse {
        let theme = theme();
        let viewport = UiRect::from_min_size(UiPoint::ZERO, self.size);
        let ui = self.ui.with_theme(&theme, viewport.size());
        let types = self.registries.types();
        let Some(TypeInfo::Struct(type_info)) = types.type_info_by_id(self.type_info) else {
            panic!("the harness type info should be a reflected struct");
        };
        let scene = self.scene.view();
        let ctx = InspectorContext {
            assets: &self.registries,
            scene: &scene,
            type_info,
            field_name: None,
        };
        let input = UiInput {
            delta_time: 1.0 / 30.0,
            ..self.input.clone()
        };
        let view = &self.view;
        let frame = self
            .runtime
            .build_frame(&ui, viewport, input, &theme, |ui| {
                let mut inspector = InspectorUi::build(ui, view, OWNER.to_owned());
                show(&mut inspector, &ctx);
                let fields = column()
                    .width(UiLength::Fill)
                    .gap(theme.spacing.sm)
                    .children(inspector.into_elements());
                ScrollArea::new("inspector")
                    .build()
                    .width(UiLength::Fill)
                    .height(UiLength::Fill)
                    .child(fields)
            });
        self.view.read(&frame, self.size.width, &Selection::none());
        let mut inspector = InspectorUi::read(&frame, &mut self.view, OWNER.to_owned());
        show(&mut inspector, &ctx);
        let response = inspector.take_response();
        self.input.keyboard.clear();
        self.input.double_clicked = false;
        self.input.focus_request = None;
        self.frame = Some(frame);
        response
    }

    /// Runs `count` frames without input and returns what each reported.
    pub fn idle(&mut self, count: usize, show: &mut Show) -> Vec<InspectorResponse> {
        (0..count).map(|_| self.frame(show)).collect()
    }

    fn layout(&self) -> &LayoutNode {
        &self.frame.as_ref().expect("a frame should have run").layout
    }

    /// The ids of the elements that show, without the [`OWNER`].
    pub fn ids(&self) -> Vec<String> {
        let mut ids = Vec::new();
        each_node(self.layout(), &mut |node| {
            let id = node.id.as_ref().map(|id| id.as_str());
            ids.extend(id.and_then(|id| id.strip_prefix(OWNER)).map(str::to_owned));
        });
        ids
    }

    fn find(&self, id: &str) -> Option<&LayoutNode> {
        self.layout().find(&format!("{OWNER}{id}").into())
    }

    /// Whether the element `id` shows.
    pub fn shows(&self, id: &str) -> bool {
        self.find(id).is_some()
    }

    /// Where the element `id` is. Ids are given without the [`OWNER`].
    pub fn rect(&self, id: &str) -> UiRect {
        let node = self
            .find(id)
            .unwrap_or_else(|| panic!("no element {id} in {:#?}", self.ids()));
        node.rect.scaled(node.scale)
    }

    pub fn center(&self, id: &str) -> UiPoint {
        self.rect(id).center()
    }

    /// The texts the inspector shows, in the order they are painted.
    pub fn texts(&self) -> Vec<String> {
        self.placed_texts().map(|(_, text)| text).collect()
    }

    /// The text of the element `id`: the last one painted in it, as an open list has the
    /// texts of the fields under it below its own.
    pub fn text_of(&self, id: &str) -> String {
        let rect = self.rect(id);
        let inside = self.placed_texts().filter(|(at, _)| rect.contains(*at));
        inside.last().expect("the element should have a text").1
    }

    /// The width that the field with the text `shown` has for it, and the one it needs.
    pub fn text_room(&self, shown: &str) -> (f32, f32) {
        let frame = self.frame.as_ref().expect("a frame should have run");
        let mut commands = frame.paint_commands.iter();
        let field = commands.find_map(|command| match command {
            PaintCommand::TextField(field) if field.text == shown => Some(field),
            _ => None,
        });
        let field = field.unwrap_or_else(|| panic!("no field shows {shown}"));
        let needed = self.ui.measure_text(field.font, field.font_size, shown);
        (field.rect.width(), needed.width)
    }

    fn placed_texts(&self) -> impl Iterator<Item = (UiPoint, String)> + '_ {
        let frame = self.frame.as_ref().expect("a frame should have run");
        frame
            .paint_commands
            .iter()
            .filter_map(|command| match command {
                PaintCommand::Text(text) => Some((text.position, text.text.clone())),
                PaintCommand::TextField(field) => Some((field.rect.center(), field.text.clone())),
                _ => None,
            })
            // An icon is a character of a font of its own.
            .filter(|(_, text)| text.contains(char::is_alphanumeric))
    }

    pub fn move_to(&mut self, point: UiPoint) {
        self.input.pointer_position = Some(point);
    }

    /// Clicks the element `id` and returns what each frame of the click reported.
    pub fn click(&mut self, id: &str, show: &mut Show) -> Vec<InspectorResponse> {
        self.click_at(self.center(id), show)
    }

    pub fn click_at(&mut self, point: UiPoint, show: &mut Show) -> Vec<InspectorResponse> {
        self.press_at(point, false, show)
    }

    /// Clicks twice at `point`.
    pub fn double_click_at(&mut self, point: UiPoint, show: &mut Show) -> Vec<InspectorResponse> {
        let mut responses = self.press_at(point, false, show);
        responses.extend(self.press_at(point, true, show));
        responses
    }

    fn press_at(
        &mut self,
        point: UiPoint,
        double_clicked: bool,
        show: &mut Show,
    ) -> Vec<InspectorResponse> {
        self.move_to(point);
        let mut responses = vec![self.frame(show)];
        self.input.pointer_down = true;
        responses.push(self.frame(show));
        self.input.pointer_down = false;
        self.input.double_clicked = double_clicked;
        responses.push(self.frame(show));
        responses.extend(self.idle(8, show));
        responses
    }

    /// Clicks at `point` with the right button, which opens menus.
    pub fn right_click_at(&mut self, point: UiPoint, show: &mut Show) -> Vec<InspectorResponse> {
        self.move_to(point);
        let mut responses = vec![self.frame(show)];
        self.input.secondary_down = true;
        responses.push(self.frame(show));
        self.input.secondary_down = false;
        responses.extend(self.idle(8, show));
        responses
    }

    /// Drags the element `id` by `delta` and returns what each frame of the drag reported.
    pub fn drag(&mut self, id: &str, delta: (f32, f32), show: &mut Show) -> Vec<InspectorResponse> {
        let steps = [0.25, 0.5, 0.75, 1.0].map(|share| (delta.0 * share, delta.1 * share));
        self.drag_through(self.center(id), &steps, show)
    }

    /// Drags from `start` through each of `offsets` from there, one frame each, and
    /// returns what each frame reported.
    pub fn drag_through(
        &mut self,
        start: UiPoint,
        offsets: &[(f32, f32)],
        show: &mut Show,
    ) -> Vec<InspectorResponse> {
        self.move_to(start);
        let mut responses = vec![self.frame(show)];
        self.input.pointer_down = true;
        responses.push(self.frame(show));
        for (x, y) in offsets {
            self.move_to(UiPoint::new(start.x + x, start.y + y));
            responses.push(self.frame(show));
        }
        self.input.pointer_down = false;
        responses.push(self.frame(show));
        responses.extend(self.idle(2, show));
        responses
    }

    /// Opens the list of the field `id` and picks `option` from it. Returns what the
    /// frames of the pick reported.
    pub fn pick(&mut self, id: &str, option: &str, show: &mut Show) -> Vec<InspectorResponse> {
        let opened = self.click(id, show);
        assert!(!any_changed(&opened), "opening {id} reported {opened:?}");
        self.click(&format!("{id}:list-option-{option}"), show)
    }

    /// Types `text` into the focused field.
    pub fn type_text(&mut self, text: &str, show: &mut Show) -> Vec<InspectorResponse> {
        self.keyboard(UiKeyboardEvent::Text(text.to_owned()), show)
    }

    pub fn press_key(&mut self, key: UiKey, show: &mut Show) -> Vec<InspectorResponse> {
        self.keyboard(UiKeyboardEvent::Key(key), show)
    }

    fn keyboard(&mut self, event: UiKeyboardEvent, show: &mut Show) -> Vec<InspectorResponse> {
        self.input.keyboard.push(event);
        self.idle(2, show)
    }

    /// Takes focus from the inspector, as a press in another panel does.
    pub fn blur(&mut self, show: &mut Show) -> Vec<InspectorResponse> {
        self.input.focus_request = Some(FocusRequest::Clear);
        self.idle(2, show)
    }
}

fn each_node(node: &LayoutNode, visit: &mut impl FnMut(&LayoutNode)) {
    visit(node);
    let tooltip = node.tooltip.as_deref();
    for inside in node.children.iter().chain(&node.dialogs).chain(tooltip) {
        each_node(inside, visit);
    }
}

/// Every response of a sequence combined.
pub(crate) fn combined(responses: &[InspectorResponse]) -> InspectorResponse {
    responses
        .iter()
        .fold(InspectorResponse::NONE, |all, response| all | *response)
}

/// Whether any frame of a sequence reported a change.
pub(crate) fn any_changed(responses: &[InspectorResponse]) -> bool {
    responses.iter().any(|response| response.changed)
}

/// Asserts that a drag reports its start before its stop, and a change between them.
pub(crate) fn assert_drag(responses: &[InspectorResponse]) {
    let start = responses.iter().position(|r| r.drag_started);
    let change = responses.iter().position(|r| r.changed);
    let stop = responses.iter().rposition(|r| r.drag_stopped);
    assert!(
        start.is_some() && start <= change && change.is_some() && change <= stop,
        "drag reported {responses:?}"
    );
}
