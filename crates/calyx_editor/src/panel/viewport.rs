//! The scene view: the image of the scene, the camera that looks at it, picking, and the
//! gizmo that moves the selected object.
//!
//! The UI library draws the toolbar and the image. An egui response in the place of the
//! image takes the input, as the camera reads it through [`Input`] and the gizmo is egui's.

use crate::camera::CameraLike;
use crate::panel::Panel;
use crate::scene_document::SceneDocument;
use crate::scene_edit::{write_untracked, SceneEdit, UntrackedScene};
use crate::selection::SelectionType;
use crate::ui::theme::{
    check_box, hairline, icon, name_list, option_room, picker, quiet_look, strong, toggle_tool,
    tool_group, wrapping_toolbar, CONTROL_HEIGHT, FIELD_ICON, FIELD_OF_VIEW_WIDTH, POPUP_MOTION,
};
use crate::ui::{has_focus, Screen};
use crate::EditorAppState;
use calyx_engine::context::GameContext;
use calyx_engine::input::Input;
use calyx_engine::math::Transform;
use calyx_engine::render::{GBufferView, GizmoCategories, GizmoCategory};
use calyx_engine::scene::GameObject;
use calyx_engine::ui::{
    column, image, row, stack, text, AlignItems, Anchor, CornerRadius, EdgeInsets, Element,
    NumberField, Popover, Theme, UiContext, UiCursor, UiFrame, UiImage, UiLength,
};
use egui::epaint::Vertex;
use egui::Ui;
use egui::{Color32, Key, Mesh, Modifiers, PointerButton, Pos2, Response, Rgba, Sense};
use mint::ColumnMatrix4;
use nalgebra::{Quaternion, UnitQuaternion};
use nalgebra_glm::{DMat4, DQuat, DVec3, Mat4, Quat, Vec3};
use transform_gizmo_egui::config::DEFAULT_SNAP_ANGLE;
use transform_gizmo_egui::math::Transform as GizmoTransform;
use transform_gizmo_egui::mint::RowMatrix4;
use transform_gizmo_egui::{
    EnumSet, Gizmo, GizmoConfig, GizmoInteraction, GizmoMode, GizmoOrientation, GizmoResult,
    GizmoVisuals,
};
use uuid::Uuid;

const VIEW: &str = "scene/view";
const IMAGE: &str = "scene/image";
const SHOWN: &str = "scene/shown";
const SHOWN_LIST: &str = "scene/shown-list";
const FIELD_OF_VIEW: &str = "scene/field-of-view";
const PARTICLES: &str = "scene/particles";
const GIZMOS: &str = "scene/gizmos";
const GIZMO_LIST: &str = "scene/gizmo-list";
const ALL_GIZMOS: &str = "scene/gizmos/all";
const GIZMO_STATUS: &str = "scene/gizmo-status";
const MOVE: &str = "scene/move";
const ROTATE: &str = "scene/rotate";
const SCALE: &str = "scene/scale";
const AXES: &str = "scene/axes";
const SNAP: &str = "scene/snap";
const FLY_HELP: &str = "scene/fly-help";
/// The keys that fly the camera, as [`EditorCamera::action_map`] binds them.
///
/// [`EditorCamera::action_map`]: crate::camera::EditorCamera::action_map
const FLY_KEYS: &str = "WASD to fly, Space up, Shift down, Ctrl faster";
/// As wide as the longer name of the axes needs, so that the toolbar does not move.
const AXES_WIDTH: f32 = 68.0;
/// The ways the handle changes the selected object: the button, its icon, what it does,
/// its key and the parts of the handle.
const HANDLES: [(&str, &str, &str, Key, fn() -> EnumSet<GizmoMode>); 3] = [
    (MOVE, "move", "Move", Key::Q, GizmoMode::all_translate),
    (ROTATE, "rotate", "Rotate", Key::E, GizmoMode::all_rotate),
    (SCALE, "scale", "Scale", Key::R, GizmoMode::all_scale),
];

pub struct PanelViewport {
    /// Whether the list of what the view can show is open.
    choosing_shown: bool,
    /// Whether the list of gizmo categories is open.
    choosing_gizmos: bool,
    gizmo: Gizmo,
    /// The gizmo drag in progress, from its first move to the pointer's
    /// release.
    transform_edit: Option<GizmoDrag>,
    /// Set when a drag was abandoned before the pointer's release, such as
    /// when the selection changed mid-drag: the gizmo's results are ignored
    /// until the release, since they are relative to the abandoned drag.
    drag_suspended: bool,
    /// How far the gizmo has moved the object in the drag in progress.
    gizmo_status: Option<String>,
    /// Whether the user flies the camera.
    flying: bool,
    last_viewport_pass: Option<u64>,
}

impl Default for PanelViewport {
    fn default() -> Self {
        Self {
            choosing_shown: false,
            choosing_gizmos: false,
            gizmo: Gizmo::new(GizmoConfig::default()),
            transform_edit: None,
            drag_suspended: false,
            gizmo_status: None,
            flying: false,
            last_viewport_pass: None,
        }
    }
}

const GIZMO_VISUALS: GizmoVisuals = GizmoVisuals {
    x_color: Color32::from_rgb(255, 0, 148),
    y_color: Color32::from_rgb(148, 255, 0),
    z_color: Color32::from_rgb(0, 148, 255),
    s_color: Color32::from_rgb(255, 255, 255),
    inactive_alpha: 0.4,
    highlight_alpha: 1.0,
    highlight_color: Some(Color32::from_rgb(255, 215, 0)),
    stroke_width: 3.5,
    gizmo_size: 75.0,
};

impl Panel for PanelViewport {
    fn screen(&self) -> &dyn Screen {
        self
    }

    fn screen_mut(&mut self) -> &mut dyn Screen {
        self
    }

    fn view(&self) -> Option<&'static str> {
        Some(VIEW)
    }

    fn show_view(&mut self, ui: &mut Ui, state: &mut EditorAppState) {
        let response = self.viewport(ui, state);
        self.flying = response.dragged_by(PointerButton::Secondary);
        self.gizmo(ui, state, &response);
    }
}

impl Screen for PanelViewport {
    fn build(&self, ui: &UiContext, theme: &Theme, state: &EditorAppState) -> Element {
        let view = &state.view;
        let handles = HANDLES.map(|(id, icon, name, key, modes)| {
            toggle_tool(theme, icon, view.gizmo_modes == modes())
                .id(id)
                .tooltip(text(format!("{name} ({})", key.name())))
        });
        let snap = toggle_tool(theme, "magnet", view.snaps)
            .id(SNAP)
            .tooltip(text(format!(
                "Snap to steps of 1 unit or {:.1}°. Shift takes longer steps. Hold Ctrl to \
                 snap while this is off",
                (DEFAULT_SNAP_ANGLE / 2.0).to_degrees()
            )));
        let handle = handles
            .into_iter()
            .chain([axes(theme, view.gizmo_orientation), snap]);
        let list = self.choosing_shown.then(|| {
            let shown = std::iter::once(None).chain(GBufferView::ALL.map(Some));
            let chosen = shown_name(view.gbuffer_view);
            name_list(ui, SHOWN_LIST, shown.map(shown_name), chosen)
        });
        let shown = picker(theme, "View", shown_name(view.gbuffer_view))
            .id(SHOWN)
            .tooltip(text(
                "The lit scene, or one target of the deferred G-buffer",
            ))
            .children(list);
        let degrees = view.camera.camera.fov_x.to_degrees();
        let field_of_view = NumberField::new(FIELD_OF_VIEW, degrees.into())
            .range(30.0..=160.0)
            .step(1.0)
            .decimals(0)
            .unit("°")
            .leading(icon("camera", FIELD_ICON, theme.colors.muted.on))
            .build()
            .width(UiLength::Px(FIELD_OF_VIEW_WIDTH))
            .height(UiLength::Px(CONTROL_HEIGHT))
            .flex_shrink(0.0)
            .tooltip(text(
                "The camera's field of view. Hold the right mouse button in the \
                 view to look around and fly",
            ));
        let particles = toggle_tool(theme, "smoke", view.preview_particles)
            .id(PARTICLES)
            .tooltip(text("Simulate particles in edit mode"));
        let list = self.choosing_gizmos.then(|| gizmo_list(theme, view.gizmos));
        let gizmos = picker(theme, "Gizmos", &shown_gizmos(view.gizmos))
            .id(GIZMOS)
            .tooltip(text("The lines and icons drawn over the scene"))
            .children(list);
        let image = image(IMAGE)
            .id(VIEW)
            .tab_stop(false)
            .width(UiLength::Fill)
            .height(UiLength::Fill);
        let status = self.gizmo_status.as_deref().map(|status| {
            strong(theme, status)
                .id(GIZMO_STATUS)
                .anchor(Anchor::BottomLeft)
                .margin(EdgeInsets::all(theme.spacing.sm))
        });
        let fly_help = self.flying.then(|| {
            row()
                .id(FLY_HELP)
                .anchor(Anchor::BottomCenter)
                .margin(EdgeInsets::all(theme.spacing.md))
                .padding(EdgeInsets::symmetric(theme.spacing.md, theme.spacing.xs))
                .background(theme.tooltip.background)
                .radius(CornerRadius::all(theme.corners.sm))
                .child(text(FLY_KEYS))
        });
        let view = stack()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .child(image)
            .children(status)
            .children(fly_help);
        column()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .children([
                wrapping_toolbar(theme).children([
                    tool_group(theme, handle),
                    tool_group(theme, [particles, gizmos]),
                    shown,
                    field_of_view,
                ]),
                view,
            ])
    }

    fn update(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        let view = &mut state.view;
        if frame.clicked(SHOWN) {
            self.choosing_shown = true;
        }
        if let Some(name) = frame.picked(SHOWN_LIST) {
            view.gbuffer_view = GBufferView::ALL.into_iter().find(|it| it.label() == name);
        }
        if frame.close_requested(SHOWN_LIST) {
            self.choosing_shown = false;
        }
        if let Some(degrees) = frame.number(FIELD_OF_VIEW) {
            view.camera.camera.fov_x = (degrees as f32).to_radians();
        }
        for (id, .., modes) in HANDLES {
            if frame.clicked(id) {
                view.gizmo_modes = modes();
            }
        }
        if frame.clicked(AXES) {
            view.gizmo_orientation = other_axes(view.gizmo_orientation);
        }
        if frame.clicked(SNAP) {
            view.snaps = !view.snaps;
        }
        if frame.clicked(PARTICLES) {
            view.preview_particles = !view.preview_particles;
        }
        if frame.clicked(GIZMOS) {
            self.choosing_gizmos = true;
        }
        if frame.clicked(ALL_GIZMOS) {
            view.gizmos = match view.gizmos {
                GizmoCategories::ALL => GizmoCategories::NONE,
                _ => GizmoCategories::ALL,
            };
        }
        for category in GizmoCategory::ALL {
            if frame.clicked(gizmos_id(category)) {
                view.gizmos.toggle(category);
            }
        }
        if frame.close_requested(GIZMO_LIST) {
            self.choosing_gizmos = false;
        }
    }

    fn image(&mut self, key: &str, state: &mut EditorAppState) -> Option<UiImage> {
        let texture = || state.view.scene_renderer.scene_ui_texture_id();
        (key == IMAGE).then(|| texture().map_or(UiImage::Loading, UiImage::Texture))
    }
}

/// What the view shows: the lit image, or one G-buffer target in its place.
fn shown_name(shown: Option<GBufferView>) -> &'static str {
    shown.map_or("Lit", GBufferView::label)
}

/// The id of the check box of `category`.
fn gizmos_id(category: GizmoCategory) -> String {
    format!("scene/gizmos/{}", category.label())
}

/// How many of the gizmo categories show.
fn shown_gizmos(shown: GizmoCategories) -> String {
    let all = GizmoCategory::ALL;
    match all.iter().filter(|it| shown.contains(**it)).count() {
        0 => "None".into(),
        count if count == all.len() => "All".into(),
        count => format!("{count} of {}", all.len()),
    }
}

/// The gizmo categories to choose from. It stays open while the user does.
fn gizmo_list(theme: &Theme, shown: GizmoCategories) -> Element {
    let option = |id: &str, name: &str, is_on: bool| {
        option_room(theme, check_box(name, is_on).id(id))
            .height(UiLength::Px(CONTROL_HEIGHT))
            .width(UiLength::Fill)
    };
    let categories = GizmoCategory::ALL.map(|category| {
        let is_on = shown.contains(category);
        option(&gizmos_id(category), category.label(), is_on)
    });
    Popover::new(GIZMO_LIST)
        .build()
        .padding(EdgeInsets::symmetric(theme.spacing.lg, theme.spacing.sm))
        .child(option(ALL_GIZMOS, "All", shown == GizmoCategories::ALL))
        .child(hairline(theme))
        .children(categories)
        .enter(POPUP_MOTION)
        .leave(POPUP_MOTION)
}

/// The button that names the axes the handle follows and changes them.
fn axes(theme: &Theme, orientation: GizmoOrientation) -> Element {
    let (name, picture, hint) = match orientation {
        GizmoOrientation::Global => ("World", "world", "The handle follows the world's axes (Z)"),
        GizmoOrientation::Local => ("Local", "cube", "The handle follows the object's axes (Z)"),
    };
    row()
        .id(AXES)
        .cursor(UiCursor::Hand)
        .flex_shrink(0.0)
        .width(UiLength::Px(AXES_WIDTH))
        .height(UiLength::Px(CONTROL_HEIGHT))
        .padding(EdgeInsets::symmetric(theme.spacing.sm, 0.0))
        .gap(theme.spacing.sm)
        .align_items(AlignItems::Center)
        .look(quiet_look(theme))
        .radius(CornerRadius::all(theme.corners.sm))
        .tooltip(text(hint))
        .children([icon(picture, FIELD_ICON, theme.colors.muted.on), text(name)])
}

fn other_axes(orientation: GizmoOrientation) -> GizmoOrientation {
    match orientation {
        GizmoOrientation::Global => GizmoOrientation::Local,
        GizmoOrientation::Local => GizmoOrientation::Global,
    }
}

impl PanelViewport {
    /// Takes the input over the image, which fills `ui`, and moves the camera with it.
    fn viewport(&self, ui: &mut Ui, app_state: &mut EditorAppState) -> Response {
        let id = ui.id().with(VIEW);
        let res = ui.interact(ui.max_rect(), id, Sense::click_and_drag());
        if ui.input(|input| input.pointer.any_pressed()) {
            if has_pointer(&res) {
                res.request_focus();
            } else {
                res.surrender_focus();
            }
        }
        let is_active = res.dragged_by(PointerButton::Secondary);
        let camera = &mut app_state.view.camera;
        let game = &app_state.session.game;
        let input = Input::from_ctx(ui.ctx(), Some(&res), &mut camera.input, is_active);
        camera.update(&game.resources.time, &input);
        app_state.view.viewport_size = res.rect.size();
        app_state.view.viewport_response = Some(res.clone());
        res
    }

    fn gizmo(&mut self, ui: &mut Ui, app_state: &mut EditorAppState, viewport_response: &Response) {
        let pass = ui.ctx().cumulative_pass_nr();
        let viewport_is_continuous =
            Self::viewport_pass_is_continuous(self.last_viewport_pass, pass);
        self.last_viewport_pass = Some(pass);
        ui.set_clip_rect(viewport_response.rect);
        let snap = app_state.view.snaps || ui.input(|input| input.modifiers.ctrl);
        let snap_coarse = ui.input(|input| input.modifiers.shift);
        let snap_distance = if snap_coarse { 10.0 } else { 1.0 };
        let snap_angle = if snap_coarse {
            DEFAULT_SNAP_ANGLE
        } else {
            DEFAULT_SNAP_ANGLE / 2.0
        };

        self.gizmo_status = None;
        let mut gizmo_focused = false;
        let mut selected_game_object = false;
        let pointer_in_viewport = has_pointer(viewport_response);
        let hovered_game_object = self.hovered_game_object(ui, viewport_response, app_state);
        app_state.view.hovered_game_object = hovered_game_object;

        let selected = app_state
            .session
            .selection
            .first(SelectionType::GameObject)
            .filter(|id| {
                app_state
                    .session
                    .game
                    .scenes
                    .simulation_scene()
                    .find(*id)
                    .is_some()
            });
        self.end_mismatched_drag(
            &mut app_state.session.document,
            &mut app_state.session.game,
            selected,
        );

        if let Some(game_object) = app_state
            .session
            .selection
            .first(SelectionType::GameObject)
            .and_then(|id| app_state.session.game.scenes.simulation_scene().find(id))
        {
            selected_game_object = true;
            let view_matrix = RowMatrix4::from(<DMat4 as Into<ColumnMatrix4<f64>>>::into(
                nalgebra::convert::<Mat4, DMat4>(app_state.view.camera.transform.inverse_matrix()),
            ));
            let projection_matrix = RowMatrix4::from(<DMat4 as Into<ColumnMatrix4<f64>>>::into(
                nalgebra::convert::<Mat4, DMat4>(app_state.view.camera.camera.projection),
            ));
            self.gizmo.update_config(GizmoConfig {
                view_matrix,
                projection_matrix,
                viewport: viewport_response.rect,
                modes: app_state.view.gizmo_modes,
                mode_override: None,
                orientation: app_state.view.gizmo_orientation,
                pivot_point: Default::default(),
                snapping: snap,
                snap_angle,
                snap_distance,
                snap_scale: snap_distance,
                visuals: GIZMO_VISUALS,
                pixels_per_point: ui.ctx().pixels_per_point(),
            });
            let transform = app_state
                .session
                .game
                .scenes
                .simulation_scene()
                .world_transform(game_object);
            if let Some((result, transforms)) = self.interact_gizmo(
                ui,
                viewport_response,
                pointer_in_viewport,
                &[to_gizmo_transform(transform)],
            ) {
                if !self.drag_suspended {
                    let res = from_gizmo_transform(transforms[0]);
                    let game = &mut app_state.session.game;
                    let document = &app_state.session.document;
                    self.transform_edit
                        .get_or_insert_with(|| GizmoDrag::begin(document, game, game_object))
                        .move_to(game, res.matrix());
                    self.gizmo_status = gizmo_status(&result);
                }
            }
            gizmo_focused = self.gizmo.is_focused();
        }

        if !ui.input(|input| input.pointer.button_down(PointerButton::Primary)) {
            self.drag_suspended = false;
            if let Some(drag) = self.transform_edit.take() {
                // A drag the viewport missed frames of, or whose object went
                // away, may have a capture that no longer matches the scene.
                if viewport_is_continuous && selected_game_object {
                    drag.commit(&mut app_state.session.document, &app_state.session.game);
                } else {
                    drag.abandon(&mut app_state.session.document, &mut app_state.session.game);
                }
            }
        }

        if viewport_response.clicked_by(PointerButton::Primary) && !gizmo_focused {
            let clicked_game_object = self
                .viewport_pixel(ui, viewport_response, app_state)
                .and_then(|(pixel_x, pixel_y)| {
                    app_state
                        .view
                        .scene_renderer
                        .pick_game_object(pixel_x, pixel_y)
                });
            if let Some(game_object_id) = clicked_game_object {
                app_state.session.selection =
                    crate::selection::Selection::from_id(SelectionType::GameObject, game_object_id);
            }
        }
        if !Self::transform_shortcuts_enabled(
            has_focus(viewport_response),
            viewport_response.dragged_by(PointerButton::Secondary),
        ) {
            return;
        }
        for (.., key, modes) in HANDLES {
            if ui.input_mut(|input| input.consume_key(Modifiers::NONE, key)) {
                app_state.view.gizmo_modes = modes();
            }
        }
        if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Z)) {
            app_state.view.gizmo_orientation = other_axes(app_state.view.gizmo_orientation);
        }
    }

    fn hovered_game_object(
        &self,
        ui: &Ui,
        viewport_response: &Response,
        app_state: &mut EditorAppState,
    ) -> Option<uuid::Uuid> {
        let (pixel_x, pixel_y) = self.viewport_pixel(ui, viewport_response, app_state)?;
        app_state
            .view
            .scene_renderer
            .request_pick_game_object(pixel_x, pixel_y)
    }

    fn viewport_pixel(
        &self,
        ui: &Ui,
        viewport_response: &Response,
        app_state: &EditorAppState,
    ) -> Option<(u32, u32)> {
        if viewport_response.dragged_by(PointerButton::Secondary) {
            return None;
        }
        if !has_pointer(viewport_response) {
            return None;
        }
        let pointer_pos = ui.ctx().pointer_hover_pos()?;
        let (width, height) = app_state.view.scene_renderer.scene_texture_size();
        if width == 0
            || height == 0
            || viewport_response.rect.width() <= 0.0
            || viewport_response.rect.height() <= 0.0
        {
            return None;
        }

        let x = ((pointer_pos.x - viewport_response.rect.left()) / viewport_response.rect.width())
            .clamp(0.0, 0.999_999);
        let y = ((pointer_pos.y - viewport_response.rect.top()) / viewport_response.rect.height())
            .clamp(0.0, 0.999_999);
        let pixel_x = (x * width as f32).floor() as u32;
        let pixel_y = (y * height as f32).floor() as u32;
        Some((pixel_x, pixel_y))
    }

    fn interact_gizmo(
        &mut self,
        ui: &Ui,
        viewport_response: &Response,
        pointer_in_viewport: bool,
        transforms: &[GizmoTransform],
    ) -> Option<(GizmoResult, Vec<GizmoTransform>)> {
        let cursor_pos = ui.ctx().pointer_hover_pos().unwrap_or_default();
        let hovered = pointer_in_viewport
            && !ui.input(|input| input.pointer.button_down(PointerButton::Secondary));
        let gizmo_result = self.gizmo.update(
            GizmoInteraction {
                cursor_pos: (cursor_pos.x, cursor_pos.y),
                hovered,
                drag_started: hovered
                    && ui.input(|input| input.pointer.button_pressed(PointerButton::Primary)),
                dragging: hovered
                    && ui.input(|input| input.pointer.button_down(PointerButton::Primary)),
            },
            transforms,
        );

        let draw_data = self.gizmo.draw();
        let mesh = Mesh {
            indices: draw_data.indices,
            vertices: draw_data
                .vertices
                .into_iter()
                .zip(draw_data.colors)
                .map(|(pos, [r, g, b, a])| Vertex {
                    pos: pos.into(),
                    uv: Pos2::default(),
                    color: Rgba::from_rgba_premultiplied(r, g, b, a).into(),
                })
                .collect(),
            ..Default::default()
        };
        ui.painter_at(viewport_response.rect).add(mesh);

        gizmo_result
    }

    /// Abandons the pending drag when `selected`, the selected object, is no
    /// longer the object it drags, and ignores the gizmo until the pointer's
    /// release.
    fn end_mismatched_drag(
        &mut self,
        document: &mut SceneDocument,
        game: &mut GameContext,
        selected: Option<Uuid>,
    ) {
        if self
            .transform_edit
            .as_ref()
            .is_some_and(|drag| Some(drag.object) != selected)
        {
            if let Some(drag) = self.transform_edit.take() {
                drag.abandon(document, game);
            }
            self.drag_suspended = true;
        }
    }

    fn viewport_pass_is_continuous(last_pass: Option<u64>, pass: u64) -> bool {
        last_pass.is_none_or(|last_pass| last_pass.saturating_add(1) >= pass)
    }

    fn transform_shortcuts_enabled(viewport_has_focus: bool, camera_dragging: bool) -> bool {
        viewport_has_focus && !camera_dragging
    }
}

/// How far the gizmo has moved the object since the drag began.
fn gizmo_status(result: &GizmoResult) -> Option<String> {
    match result {
        GizmoResult::Rotation { total, .. } => {
            Some(format!("{:.1} deg, {:.2} rad", total.to_degrees(), total))
        }
        GizmoResult::Translation { total, .. } | GizmoResult::Scale { total } => Some(format!(
            "dX: {:.2}, dY: {:.2}, dZ: {:.2}",
            total.x, total.y, total.z
        )),
        GizmoResult::Arcball { .. } => None,
    }
}

/// Whether the pointer is over the view and not in use elsewhere, as while the user drags a
/// tab over it or a list lies there.
fn has_pointer(view: &Response) -> bool {
    view.contains_pointer() && view.hovered()
}

/// A gizmo drag of one game object, from its first move to its end.
///
/// A drag that ends normally is one undo step. A drag that cannot be recorded,
/// because the viewport missed frames of it or its object is no longer
/// selected, is abandoned: the object gets back the local transform it had
/// before the drag, so no change is left that undo and the dirty mark do not
/// know about. That holds only while nothing else has used the drag's writes:
/// once an edit was recorded, an undo or redo made, or the scene saved since
/// the drag began, every snapshot taken since holds the dragged transform, so
/// the drag is kept as part of them instead. A transform written since the
/// drag's last move is also left alone.
struct GizmoDrag {
    edit: SceneEdit,
    /// The dragged object.
    object: Uuid,
    /// The object's local transform before the drag.
    before: Mat4,
    /// The object's local transform after the drag's last move.
    after: Option<Mat4>,
    /// The scene document's revision when the drag began.
    revision: u64,
    /// Whether the drag writes a simulation copy of the scene rather than
    /// the authoring scene.
    simulating: bool,
}

impl GizmoDrag {
    fn begin(document: &SceneDocument, game: &GameContext, game_object: GameObject) -> Self {
        let scene = game.scenes.simulation_scene();
        Self {
            edit: SceneEdit::begin("Transform game object"),
            object: scene.uuid(game_object),
            before: scene.transform(game_object).matrix(),
            after: None,
            revision: document.revision(),
            simulating: game.scenes.has_simulation_scene(),
        }
    }

    /// Moves the object to the world transform `matrix`.
    fn move_to(&mut self, game: &mut GameContext, matrix: Mat4) {
        let scene = self.edit.scene_mut(game);
        if let Some(game_object) = scene.find(self.object) {
            scene.set_world_transform(game_object, matrix);
            self.after = Some(scene.transform(game_object).matrix());
        }
    }

    /// Records the drag as one undo step.
    fn commit(self, document: &mut SceneDocument, game: &GameContext) {
        self.edit.commit(document, game);
    }

    /// Ends a drag that cannot be recorded, restoring the object's transform
    /// in the scene the drag wrote unless something wrote or captured it
    /// since. A simulation copy that has since been dropped took the drag's
    /// writes with it. A rollback of the authoring scene goes to the document
    /// as a write outside its history.
    fn abandon(self, document: &mut SceneDocument, game: &mut GameContext) {
        self.edit.cancel();
        let scene = match (self.simulating, game.scenes.has_simulation_scene()) {
            (false, _) => UntrackedScene::Authoring,
            (true, true) => UntrackedScene::Shown,
            (true, false) => return,
        };
        // Only a transform the drag still owns, and that no snapshot or save
        // has taken since, is rolled back.
        let unrecorded = self.simulating || document.revision() == self.revision;
        let rolled_back = write_untracked(game, scene, |scene| {
            let Some(game_object) = scene.find(self.object) else {
                return false;
            };
            if !unrecorded || self.after != Some(scene.transform(game_object).matrix()) {
                return false;
            }
            scene.set_transform(game_object, &self.before);
            true
        });
        if rolled_back && !self.simulating {
            document.scene_written_outside_history(game);
        }
    }
}

/// `transform` as the gizmo library's transform.
fn to_gizmo_transform(transform: Transform) -> GizmoTransform {
    GizmoTransform {
        scale: nalgebra::convert::<Vec3, DVec3>(transform.scale).into(),
        rotation: nalgebra::convert::<Quat, DQuat>(*transform.rotation.quaternion()).into(),
        translation: nalgebra::convert::<Vec3, DVec3>(transform.position).into(),
    }
}

/// The gizmo library's `transform` as an engine transform.
fn from_gizmo_transform(transform: GizmoTransform) -> Transform {
    Transform::from_components(
        Vec3::new(
            transform.translation.x as f32,
            transform.translation.y as f32,
            transform.translation.z as f32,
        ),
        UnitQuaternion::new_normalize(Quaternion::new(
            transform.rotation.s as f32,
            transform.rotation.v.x as f32,
            transform.rotation.v.y as f32,
            transform.rotation.v.z as f32,
        )),
        Vec3::new(
            transform.scale.x as f32,
            transform.scale.y as f32,
            transform.scale.z as f32,
        ),
    )
}

#[cfg(test)]
mod tests;
