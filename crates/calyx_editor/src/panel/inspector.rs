//! The Inspector: the components of the selected object in sections, or the fields of the
//! selected asset, or of the state or the transition selected in the Animator.

use std::cell::Cell;
use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, Instant};

use calyx_engine::assets::animation_graph::AnimationGraph;
use calyx_engine::component::ComponentID;
use calyx_engine::reflect::TypeInfo;
use calyx_engine::scene::GameObject;
use calyx_engine::ui::{
    column, row, text, AlignItems, Anchor, EdgeInsets, Element, Menu, MenuItem, ScrollArea, Theme,
    UiContext, UiFrame, UiImage, UiLength, UiPoint,
};
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::actions::EditorAction;
use crate::commands;
use crate::file_dialog::FileDialog;
use crate::panel::Panel;
use crate::reflect_ui::asset_inspector::{AssetInspector, AssetInspectorContext};
use crate::reflect_ui::assets::animation_graph_inspector::AnimationGraphInspector;
use crate::reflect_ui::assets::post_process_profile_inspector::PostProcessProfileInspector;
use crate::reflect_ui::component_inspector::ComponentInspector;
use crate::reflect_ui::inspector_ui::{InspectorUi, InspectorView, THUMBNAIL};
use crate::reflect_ui::pinned_components::PinState;
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::InspectorContext;
use crate::selection::SelectionType;
use crate::session::EditorSession;
use crate::thumbnail::{ThumbnailPriority, ThumbnailView};
use crate::ui::theme::{
    action, check_box, hairline, icon, option_room, title, tool, CONTROL_HEIGHT, HEAD_ICON,
    PANEL_MARGIN, POPUP_MOTION,
};
use crate::ui::{element_rect, Screen};
use crate::EditorAppState;

mod add_component;

/// The element that all of the inspector is in.
const SCROLL: &str = "inspector";
const CREATE_PROFILE: &str = "inspector/create-profile";
const MORE: &str = "inspector/more";
const MORE_MENU: &str = "inspector/more-menu";
const SAVE: &str = "inspector/save";
const VISIBLE: &str = "inspector/visible";
const COPY_ID: &str = "inspector/copy-id";
/// How long after an edit an asset that saves its edits is written.
const SAVE_DELAY: Duration = Duration::from_secs(1);

impl Panel for PanelInspector {
    fn screen(&self) -> &dyn Screen {
        self
    }

    fn screen_mut(&mut self) -> &mut dyn Screen {
        self
    }
}

/// What the inspector shows.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Object(GameObject),
    Asset(Uuid),
    /// A state of an animation graph.
    Node {
        graph: Uuid,
        id: Uuid,
    },
    Transition {
        graph: Uuid,
        id: Uuid,
    },
}

impl Shown {
    /// The selection, if there is an inspector for it.
    fn of(state: &EditorAppState) -> Option<Self> {
        let selection = &state.session.selection;
        let scene = state.session.game.scenes.simulation_scene();
        let id = selection.first(selection.ty())?;
        match selection.ty() {
            SelectionType::GameObject => scene.find(id).map(Self::Object),
            SelectionType::Asset => asset_inspector(state, id).map(|_| Self::Asset(id)),
            SelectionType::AnimationNode(graph) => Some(Self::Node { graph, id }),
            SelectionType::AnimationTransition(graph) => Some(Self::Transition { graph, id }),
            SelectionType::None => None,
        }
    }
}

#[derive(Default)]
pub struct PanelInspector {
    view: InspectorView,
    /// What the last frame showed.
    shown: Option<Shown>,
    /// The asset with an edit that is to be written, and when that was.
    unsaved: Option<(Uuid, Instant)>,
}

impl Screen for PanelInspector {
    fn build(&self, ui: &UiContext, theme: &Theme, state: &EditorAppState) -> Element {
        let content = match Shown::of(state) {
            Some(Shown::Object(object)) => self.build_object(ui, theme, state, object),
            Some(Shown::Asset(asset)) => self.build_asset(ui, theme, state, asset),
            Some(Shown::Node { graph, id }) => {
                self.build_animation(ui, theme, "Animation Node", id, |ui| {
                    show_node(ui, state, graph, id);
                })
            }
            Some(Shown::Transition { graph, id }) => {
                self.build_animation(ui, theme, "Animation Transition", id, |ui| {
                    show_transition(ui, state, graph, id);
                })
            }
            None => Vec::new(),
        };
        ScrollArea::new(SCROLL)
            .build()
            .width(UiLength::Fill)
            .height(UiLength::Fill)
            .children(content)
    }

    /// The ids of the elements hold that of what they show. So when another panel changed
    /// the selection since the frame was built, the frame has nothing for the new one.
    fn update(&mut self, frame: &UiFrame, state: &mut EditorAppState) {
        let shown = Shown::of(state);
        if self.shown != shown {
            self.view.close_popup();
            self.shown = shown;
        }
        let place = element_rect(frame, SCROLL);
        state.view.inspector_rect = place;
        if let Some(place) = place {
            self.view
                .read(frame, place.width(), &state.session.selection);
        }
        let object = match shown {
            Some(Shown::Object(object)) => Some(object),
            _ => None,
        };
        let scene = state.session.game.scenes.simulation_scene();
        let object = object.map(|object| scene.uuid(object));
        state.session.select_inspector_object(object);
        match shown {
            Some(Shown::Object(object)) => self.update_object(frame, state, object),
            Some(Shown::Asset(asset)) => self.update_asset(frame, state, asset),
            Some(Shown::Node { graph, id }) => {
                let mut ui = InspectorUi::read(frame, &mut self.view, owner(id));
                show_node(&mut ui, state, graph, id);
            }
            Some(Shown::Transition { graph, id }) => {
                let mut ui = InspectorUi::read(frame, &mut self.view, owner(id));
                show_transition(&mut ui, state, graph, id);
            }
            None => {}
        }
    }

    fn image(&mut self, key: &str, state: &mut EditorAppState) -> Option<UiImage> {
        let asset = Uuid::parse_str(key.strip_prefix(THUMBNAIL)?).ok()?;
        let assets = state.session.game.registries.assets();
        let thumbnails = state.thumbnails.handle();
        let priority = ThumbnailPriority::Normal;
        Some(match thumbnails.view_for_asset(assets, asset, priority) {
            ThumbnailView::Ready(texture) => UiImage::Texture(texture),
            // The name of the asset beside it says enough.
            _ => UiImage::Loading,
        })
    }
}

impl PanelInspector {
    /// The components of `object` in sections, under its name and the field that adds
    /// one.
    fn build_object(
        &self,
        ui: &UiContext,
        theme: &Theme,
        state: &EditorAppState,
        object: GameObject,
    ) -> Vec<Element> {
        let game = &state.session.game;
        let scene = game.scenes.simulation_scene();
        let owner = owner(scene.uuid(object));
        let mut add = InspectorUi::build(ui, &self.view, owner.clone());
        add_component::field(&mut add, &game.registries, || {
            component_type_uuids(state, object)
        });
        let mut name = InspectorUi::build(ui, &self.view, owner.clone());
        show_name(&mut name, &mut scene.name(object));
        let is_visible = scene.is_visible(object);
        let hint = if is_visible { "Hide" } else { "Show" };
        let visible = check_box("", is_visible).id(VISIBLE).tooltip(text(hint));
        let copy = tool(theme, "copy")
            .id(COPY_ID)
            .flex_shrink(0.0)
            .tooltip(text("Copy the object's ID"));
        let mut content = vec![head_row(theme)
            .child(option_room(theme, visible).flex_shrink(0.0))
            .child(head_icon(theme, "cube"))
            .children(name.into_elements())
            .child(copy)];
        content.push(under_head(theme, add.into_elements()));

        let shown = shown_components(state, object);
        let types = game.registries.types();
        let components = game.registries.components();
        let inspector = ComponentInspector::new(&state.inspector_registry);
        let view = scene.view();
        for (type_uuid, pin) in shown {
            let Some(component) = components.component(type_uuid) else {
                continue;
            };
            let Some(TypeInfo::Struct(type_info)) = types.type_info_by_id(type_uuid) else {
                continue;
            };
            let enabled = component
                .can_disable()
                .then(|| scene.is_component_enabled_dyn(object, component));
            let ctx = InspectorContext {
                assets: &game.registries,
                scene: &view,
                type_info,
                field_name: None,
            };
            let section = scene.read_component_dyn(object, component, |instance| {
                let mut ui = InspectorUi::build(ui, &self.view, owner.clone());
                let mut value = Slot::Shown(instance.as_reflect());
                inspector.show(&mut ui, &ctx, &mut value, Some(pin), enabled);
                ui.into_elements()
            });
            content.push(hairline(theme));
            content.extend(section.into_iter().flatten());
        }
        if PostProcessProfileInspector::is_volume(scene, object) {
            let explanation = "Move this volume's effects into a new post-processing profile \
                               asset, which the volume then uses";
            let button = action(theme, "Create profile")
                .id(CREATE_PROFILE)
                .width(UiLength::Fill)
                .tooltip(text(explanation));
            let around = EdgeInsets::symmetric(PANEL_MARGIN, theme.spacing.lg);
            let button = column()
                .width(UiLength::Fill)
                .flex_shrink(0.0)
                .padding(around)
                .child(button);
            content.extend([hairline(theme), button]);
        }
        content
    }

    /// Carries out what the user did to the components of `object`. Adding,
    /// removing, enabling and disabling a component are scene commands, each
    /// its own undo step; value edits are tracked per component by the scene
    /// document.
    fn update_object(&mut self, frame: &UiFrame, state: &mut EditorAppState, object: GameObject) {
        let owner = owner(state.session.game.scenes.simulation_scene().uuid(object));
        let mut add = InspectorUi::read(frame, &mut self.view, owner.clone());
        let added = add_component::field(&mut add, &state.session.game.registries, HashSet::new);
        if let Some(type_uuid) = added {
            if let Err(error) = commands::add_component(&mut state.session, object, type_uuid) {
                log::warn!("Failed to add component: {error}");
            }
        }
        self.update_name(frame, state, object, &owner);
        if frame.clicked(VISIBLE) {
            let is_visible = state
                .session
                .game
                .scenes
                .simulation_scene()
                .is_visible(object);
            commands::set_visible(&mut state.session, &[object], !is_visible);
        }
        if frame.clicked(COPY_ID) {
            let id = state.session.game.scenes.simulation_scene().uuid(object);
            state.request(EditorAction::CopyText(id.to_string()));
        }
        let asked = self.update_components(frame, state, object, &owner);
        for type_uuid in asked.removals {
            commands::remove_component(&mut state.session, object, type_uuid);
        }
        for (type_uuid, enabled) in asked.toggles {
            commands::set_component_enabled(&mut state.session, object, type_uuid, enabled);
        }
        if frame.clicked(CREATE_PROFILE) {
            let volume = state.session.game.scenes.simulation_scene().uuid(object);
            state.ask_for_file(FileDialog::SaveProfile(volume));
        }
    }

    /// Gives `object` the name typed in the head, through the scene document's edit
    /// tracker, so that all that was typed is one undo step.
    fn update_name(
        &mut self,
        frame: &UiFrame,
        state: &mut EditorAppState,
        object: GameObject,
        owner: &str,
    ) {
        let session = &mut state.session;
        let track_edits = session.document.track_inspector_edits(&session.game);
        let components = session.game.registries.components();
        let Some(component) = components.component(ComponentID::type_uuid()) else {
            return;
        };
        let shown = session.document.inspector_edits_mut().show_component(
            session.game.scenes.simulation_scene_mut(),
            object,
            component,
            track_edits,
            |instance, _| {
                let mut ui = InspectorUi::read(frame, &mut self.view, owner.to_owned());
                let instance = instance.as_reflect_mut();
                if let Some(id) = instance.downcast_mut::<ComponentID>() {
                    show_name(&mut ui, &mut id.name);
                }
                (ui.take_response(), ())
            },
        );
        if let Some(shown) = shown {
            session.document.inspector_shown(
                &session.game,
                shown.changed,
                shown.completed,
                shown.committed,
            );
        }
    }

    /// Shows each component of `object` what the user did, through the scene
    /// document's edit tracker. Applies the pin edit asked for from the menu
    /// of a section. Returns the other things asked for, in display order.
    fn update_components(
        &mut self,
        frame: &UiFrame,
        state: &mut EditorAppState,
        object: GameObject,
        owner: &str,
    ) -> Asked {
        // Play mode records no undo history, so the inspector keeps no
        // baselines there.
        let track_edits = state
            .session
            .document
            .track_inspector_edits(&state.session.game);
        let shown = shown_components(state, object);
        let types = state.session.game.registries.types();
        let components = state.session.game.registries.components();
        let inspector = ComponentInspector::new(&state.inspector_registry);
        let mut asked = Asked::default();
        let mut pin_edit = None;
        for (type_uuid, pin) in &shown {
            let Some(component) = components.component(*type_uuid) else {
                continue;
            };
            let Some(TypeInfo::Struct(type_info)) = types.type_info_by_id(*type_uuid) else {
                continue;
            };
            let enabled = component.can_disable().then(|| {
                let scene = state.session.game.scenes.simulation_scene();
                scene.is_component_enabled_dyn(object, component)
            });
            let assets = state.session.game.registries.clone();
            let Some(shown) = state.session.document.inspector_edits_mut().show_component(
                state.session.game.scenes.simulation_scene_mut(),
                object,
                component,
                track_edits,
                |instance, scene| {
                    let ctx = InspectorContext {
                        assets: &assets,
                        scene,
                        type_info,
                        field_name: None,
                    };
                    let mut ui = InspectorUi::read(frame, &mut self.view, owner.to_owned());
                    let mut value = Slot::Edited(instance.as_reflect_mut());
                    let response = inspector.show(&mut ui, &ctx, &mut value, Some(*pin), enabled);
                    (response.edit, response)
                },
            ) else {
                continue;
            };
            drop(assets);
            let response = shown.value;
            if response.remove {
                asked.removals.push(*type_uuid);
            }
            if let Some(enabled) = response.enabled {
                asked.toggles.push((*type_uuid, enabled));
            }
            if let Some(edit) = response.pin {
                pin_edit = Some((*type_uuid, edit));
            }
            state.session.document.inspector_shown(
                &state.session.game,
                shown.changed,
                shown.completed,
                shown.committed,
            );
        }
        if let Some((type_uuid, edit)) = pin_edit {
            let order: Vec<_> = shown.iter().map(|(type_uuid, _)| *type_uuid).collect();
            state
                .pinned_components
                .edit(&types, type_uuid, edit, &order);
        }
        asked
    }

    /// The fields and the sections of `asset`, under its name.
    fn build_asset(
        &self,
        ui: &UiContext,
        theme: &Theme,
        state: &EditorAppState,
        asset: Uuid,
    ) -> Vec<Element> {
        let Some(inspector) = asset_inspector(state, asset) else {
            return Vec::new();
        };
        let assets = state.session.game.registries.assets();
        let name = assets.asset_meta_from_id(asset);
        let name = name.map(|meta| meta.name.to_string()).unwrap_or_default();
        let (folder, name) = match name.rsplit_once('/') {
            Some((folder, name)) => (Some(folder), name),
            None => (None, name.as_str()),
        };
        let menu = self.view.popup(MORE_MENU).map(|_| {
            let menu = Menu::new(MORE_MENU).items([MenuItem::new(SAVE, "Save")]);
            menu.build().enter(POPUP_MOTION).leave(POPUP_MOTION)
        });
        let more = tool(theme, "more").id(MORE).children(menu);
        // Only an update can play it.
        let audio_preview = Cell::new(None);
        let ctx = asset_context(state, &audio_preview, asset);
        let mut fields = InspectorUi::build(ui, &self.view, owner(asset));
        if let Some(folder) = folder {
            fields.note(folder);
        }
        inspector.show(&mut fields, &ctx);
        let mut sections = InspectorUi::build(ui, &self.view, owner(asset));
        inspector.show_sections(&mut sections, &ctx);
        let mut content = vec![
            head(theme, "settings", name, Some(more)),
            under_head(theme, fields.into_elements()),
        ];
        content.extend(sections.into_elements());
        content
    }

    /// Asset edits apply to the loaded asset and are not undoable.
    fn update_asset(&mut self, frame: &UiFrame, state: &mut EditorAppState, asset: Uuid) {
        if frame.clicked(MORE) {
            self.view.open_popup(MORE_MENU.to_owned(), UiPoint::ZERO);
        }
        if frame.clicked(SAVE) {
            state.session.game.registries.assets().persist(asset);
        }
        if frame.close_requested(MORE_MENU) {
            self.view.close_popup();
        }
        let Some(inspector) = asset_inspector(state, asset) else {
            return;
        };
        let audio_preview = Cell::new(None);
        let ctx = asset_context(state, &audio_preview, asset);
        let mut ui = InspectorUi::read(frame, &mut self.view, owner(asset));
        inspector.show(&mut ui, &ctx);
        inspector.show_sections(&mut ui, &ctx);
        if inspector.saves_edits() && ui.take_response().changed {
            self.unsaved = Some((asset, Instant::now()));
        }
        state.view.audio_preview = audio_preview.get();
    }

    /// Writes the asset with an edit once the user made no other for a while, or selected
    /// something else. Call it in every frame, also while the inspector is hidden.
    pub(crate) fn save_edits(&mut self, state: &EditorAppState) {
        let is_over = |(asset, edited): (Uuid, Instant)| {
            edited.elapsed() >= SAVE_DELAY || Shown::of(state) != Some(Shown::Asset(asset))
        };
        if self.unsaved.is_some_and(is_over) {
            self.save_edits_now(state);
        }
    }

    /// Writes the asset with an edit, such as before the editor closes.
    pub(crate) fn save_edits_now(&mut self, state: &EditorAppState) {
        if let Some((asset, _)) = self.unsaved.take() {
            state.session.game.registries.assets().persist(asset);
        }
    }

    /// The fields that `show` adds for a part of an animation graph, under `name`.
    fn build_animation(
        &self,
        ui: &UiContext,
        theme: &Theme,
        name: &str,
        id: Uuid,
        show: impl FnOnce(&mut InspectorUi),
    ) -> Vec<Element> {
        let mut ui = InspectorUi::build(ui, &self.view, owner(id));
        show(&mut ui);
        vec![
            head(theme, "settings", name, None),
            under_head(theme, ui.into_elements()),
        ]
    }
}

/// The inspector of the type of `asset`.
fn asset_inspector(state: &EditorAppState, asset: Uuid) -> Option<&dyn AssetInspector> {
    let assets = state.session.game.registries.assets();
    let meta = assets.asset_meta_from_id(asset)?;
    state
        .inspector_registry
        .asset_inspector_lookup(meta.type_uuid)
}

fn asset_context<'a>(
    state: &'a EditorAppState,
    audio_preview: &'a Cell<Option<Uuid>>,
    asset_id: Uuid,
) -> AssetInspectorContext<'a> {
    AssetInspectorContext {
        game: &state.session.game,
        inspectors: &state.inspector_registry,
        audio_preview,
        asset_id,
    }
}

fn show_node(ui: &mut InspectorUi, state: &EditorAppState, graph: Uuid, id: Uuid) {
    let assets = state.session.game.registries.assets();
    if let Ok(graph) = assets.load_by_id::<AnimationGraph>(graph) {
        AnimationGraphInspector::show_node(ui, assets, &mut graph.write(), id);
    }
}

fn show_transition(ui: &mut InspectorUi, state: &EditorAppState, graph: Uuid, id: Uuid) {
    let assets = state.session.game.registries.assets();
    if let Ok(graph) = assets.load_by_id::<AnimationGraph>(graph) {
        AnimationGraphInspector::show_transition(ui, &mut graph.write(), id);
    }
}

/// What the user asked for in the sections of an object's components.
#[derive(Default)]
struct Asked {
    /// The components to remove.
    removals: Vec<Uuid>,
    /// The components whose switch was used, with their new state.
    toggles: Vec<(Uuid, bool)>,
}

/// What the ids of the elements of an object or an asset start with.
fn owner(id: Uuid) -> String {
    format!("inspector/{id}")
}

/// The field with the name of an object.
fn show_name(ui: &mut InspectorUi, name: &mut String) {
    ui.value("object-name", "Name", |ui| ui.text(name));
}

/// The name of what the inspector shows.
fn head(theme: &Theme, kind: &str, name: &str, more: Option<Element>) -> Element {
    head_row(theme)
        .child(head_icon(theme, kind))
        .child(
            title(theme, name)
                .width(UiLength::Fill)
                .height(UiLength::Px(CONTROL_HEIGHT))
                .text_anchor(Anchor::CenterLeft),
        )
        .children(more)
}

fn head_icon(theme: &Theme, kind: &str) -> Element {
    icon(kind, HEAD_ICON, theme.colors.primary.color).flex_shrink(0.0)
}

fn head_row(theme: &Theme) -> Element {
    row()
        .width(UiLength::Fill)
        .flex_shrink(0.0)
        .padding(EdgeInsets {
            bottom: theme.spacing.md,
            ..EdgeInsets::symmetric(PANEL_MARGIN, theme.spacing.lg)
        })
        .gap(theme.spacing.md)
        .align_items(AlignItems::Center)
}

fn under_head(theme: &Theme, fields: Vec<Element>) -> Element {
    column()
        .width(UiLength::Fill)
        .flex_shrink(0.0)
        .padding(EdgeInsets {
            top: 0.0,
            ..EdgeInsets::symmetric(PANEL_MARGIN, theme.spacing.lg)
        })
        .gap(theme.spacing.sm)
        .children(fields)
}

/// The type UUIDs of the registered components `object` has.
fn component_type_uuids(state: &EditorAppState, object: GameObject) -> HashSet<Uuid> {
    let game = &state.session.game;
    let present = game.scenes.simulation_scene().component_types(object);
    game.registries
        .components()
        .components()
        .filter(|(_, component)| present.contains(&component.component_type_id()))
        .map(|(type_uuid, _)| *type_uuid)
        .collect()
}

/// The components of `object` that have a section, pinned ones first, then the rest by
/// name. The head shows the [`ComponentID`].
fn shown_components(state: &EditorAppState, object: GameObject) -> Vec<(Uuid, PinState)> {
    let mut present = component_type_uuids(state, object);
    present.remove(&ComponentID::type_uuid());
    let types = state.session.game.registries.types();
    let named = present
        .into_iter()
        .filter_map(|uuid| Some((uuid, types.display_name(uuid)?)));
    let order = state.pinned_components.order(named);
    let pins = state.pinned_components.states(&order);
    order.into_iter().zip(pins).collect()
}

/// Moves the effects of the object `volume` into a new profile asset at `path`
/// that the volume then uses, as one undo step.
pub(crate) fn create_profile(session: &mut EditorSession, volume: Uuid, path: &Path) {
    let Some(object) = session.game.scenes.simulation_scene().find(volume) else {
        log::warn!("Created no profile: the volume was removed meanwhile");
        return;
    };
    session.flush_pending_inspector_value_edits();
    let game = &mut session.game;
    if let Some(edit) = PostProcessProfileInspector::create_as_undo_step(game, object, path) {
        session.commit_scene_edit(edit);
    }
}

#[cfg(test)]
mod tests;
