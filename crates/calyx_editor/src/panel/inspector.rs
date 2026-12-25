//! The Inspector: the components of the selected object in sections, and, for a
//! post-processing profile, its effects in the same way. The inspectors of the other
//! assets still draw with egui.

use std::cell::Cell;
use std::collections::HashSet;

use calyx_engine::assets::animation_graph::AnimationGraph;
use calyx_engine::assets::post_process_profile::PostProcessProfile;
use calyx_engine::reflect::TypeInfo;
use calyx_engine::scene::GameObject;
use calyx_engine::ui::{
    column, container, row, text, AlignItems, EdgeInsets, Element, Menu, MenuItem, ScrollArea,
    Theme, UiContext, UiFrame, UiImage, UiLength, UiPoint,
};
use calyx_engine::utils::TypeUuid;
use egui::scroll_area::ScrollBarVisibility;
use egui::{pos2, Id, Rect, Ui};
use re_ui::list_item::{LabelContent, ListItem};
use re_ui::{DesignTokens, UiExt};
use uuid::Uuid;

use crate::commands;
use crate::panel::Panel;
use crate::reflect_ui::asset_inspector::AssetInspectorContext;
use crate::reflect_ui::assets::animation_graph_inspector::AnimationGraphInspector;
use crate::reflect_ui::assets::post_process_profile_inspector::PostProcessProfileInspector;
use crate::reflect_ui::component_inspector::{type_display_name, ComponentInspector};
use crate::reflect_ui::inspector_ui::{InspectorUi, InspectorView, ObjectDrag, THUMBNAIL};
use crate::reflect_ui::pinned_components::PinState;
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::InspectorContext;
use crate::selection::SelectionType;
use crate::thumbnail::{ThumbnailPriority, ThumbnailView};
use crate::ui::theme::{
    action, hairline, icon, title, tool, HEAD_ICON, PANEL_MARGIN, POPUP_MOTION,
};
use crate::ui::{element_rect, Screen};
use crate::EditorAppState;

mod add_component;

/// The elements that all of the inspector is in: its own, or the place left to egui.
const SCROLL: &str = "inspector";
const EGUI: &str = "inspector/egui";
const CREATE_PROFILE: &str = "inspector/create-profile";
const MORE: &str = "inspector/more";
const MORE_MENU: &str = "inspector/more-menu";
const SAVE: &str = "inspector/save";

impl Panel for PanelInspector {
    fn screen(&self) -> Option<&dyn Screen> {
        Some(self)
    }

    fn screen_mut(&mut self) -> Option<&mut dyn Screen> {
        Some(self)
    }

    fn egui_place(&self, frame: &UiFrame) -> Option<Rect> {
        element_rect(frame, EGUI)
    }

    fn ui(&mut self, ui: &mut Ui, state: &mut EditorAppState) {
        Self::egui_panel(ui, state);
    }
}

/// What the engine's UI library shows. The rest is left to egui.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Object(GameObject),
    Profile(Uuid),
}

impl Shown {
    /// The selection, if it is an object or a profile. An object goes before an asset.
    fn of(state: &EditorAppState) -> Option<Self> {
        let selection = &state.session.selection;
        let scene = state.session.game.scenes.simulation_scene();
        let object = selection.first(SelectionType::GameObject);
        if let Some(object) = object.and_then(|id| scene.find(id)) {
            return Some(Self::Object(object));
        }
        let asset = selection.first(SelectionType::Asset)?;
        let assets = state.session.game.registries.assets();
        let meta = assets.asset_meta_from_id(asset)?;
        (meta.type_uuid == PostProcessProfile::type_uuid()).then_some(Self::Profile(asset))
    }
}

#[derive(Default)]
pub struct PanelInspector {
    view: InspectorView,
    /// What the last frame showed.
    shown: Option<Shown>,
}

impl Screen for PanelInspector {
    fn build(&self, ui: &UiContext, theme: &Theme, state: &EditorAppState) -> Element {
        let content = match Shown::of(state) {
            Some(Shown::Object(object)) => self.build_object(ui, theme, state, object),
            Some(Shown::Profile(profile)) => self.build_profile(ui, theme, state, profile),
            None => {
                return container()
                    .id(EGUI)
                    .tab_stop(false)
                    .width(UiLength::Fill)
                    .height(UiLength::Fill)
            }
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
        let place = [SCROLL, EGUI].iter().find_map(|id| element_rect(frame, id));
        state.view.inspector_rect = place;
        self.view.object_drag = match state.view.object_drag {
            ObjectDrag::Dropped(_, at)
                if !place.is_some_and(|place| place.contains(pos2(at.x, at.y))) =>
            {
                ObjectDrag::None
            }
            drag => drag,
        };
        if let Some(place) = place {
            self.view.read(place.width());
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
            Some(Shown::Profile(profile)) => self.update_profile(frame, state, profile),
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
        let mut content = vec![head(theme, "cube", &scene.name(object), None)];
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
        let asked = self.update_components(frame, state, object, &owner);
        for type_uuid in asked.removals {
            commands::remove_component(&mut state.session, object, type_uuid);
        }
        for (type_uuid, enabled) in asked.toggles {
            commands::set_component_enabled(&mut state.session, object, type_uuid, enabled);
        }
        if frame.clicked(CREATE_PROFILE) {
            create_profile(state, object);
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
                // A field that changes its value over several frames says when
                // it starts and ends, so no edit waits for the pointer.
                false,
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

    fn build_profile(
        &self,
        ui: &UiContext,
        theme: &Theme,
        state: &EditorAppState,
        profile: Uuid,
    ) -> Vec<Element> {
        let game = &state.session.game;
        let meta = game.registries.assets().asset_meta_from_id(profile);
        let name = meta.map(|meta| meta.name.to_string()).unwrap_or_default();
        let menu = self.view.popup(MORE_MENU).map(|_| {
            let menu = Menu::new(MORE_MENU).items([MenuItem::new(SAVE, "Save")]);
            menu.build().enter(POPUP_MOTION).leave(POPUP_MOTION)
        });
        let more = tool(theme, "more").id(MORE).children(menu);
        let mut content = vec![head(theme, "settings", &name, Some(more))];
        let mut add = InspectorUi::build(ui, &self.view, owner(profile));
        PostProcessProfileInspector::add_field(&mut add, game, profile);
        content.push(under_head(theme, add.into_elements()));
        let mut ui = InspectorUi::build(ui, &self.view, owner(profile));
        PostProcessProfileInspector::show_entries(
            &mut ui,
            game,
            &state.inspector_registry,
            profile,
        );
        content.extend(ui.into_elements());
        content
    }

    /// Asset edits apply to the loaded asset and are not undoable.
    fn update_profile(&mut self, frame: &UiFrame, state: &mut EditorAppState, profile: Uuid) {
        let game = &state.session.game;
        if frame.clicked(MORE) {
            self.view.open_popup(MORE_MENU.to_owned(), UiPoint::ZERO);
        }
        if frame.clicked(SAVE) {
            game.registries.asset_registry().persist(profile);
        }
        if frame.close_requested(MORE_MENU) {
            self.view.close_popup();
        }
        let mut ui = InspectorUi::read(frame, &mut self.view, owner(profile));
        PostProcessProfileInspector::show_entries(
            &mut ui,
            game,
            &state.inspector_registry,
            profile,
        );
        PostProcessProfileInspector::add_field(&mut ui, game, profile);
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

/// The name of what the inspector shows.
fn head(theme: &Theme, kind: &str, name: &str, more: Option<Element>) -> Element {
    row()
        .width(UiLength::Fill)
        .flex_shrink(0.0)
        .padding(EdgeInsets {
            bottom: theme.spacing.md,
            ..EdgeInsets::symmetric(PANEL_MARGIN, theme.spacing.lg)
        })
        .gap(theme.spacing.md)
        .align_items(AlignItems::Center)
        .child(icon(kind, HEAD_ICON, theme.colors.primary.color).flex_shrink(0.0))
        .child(title(theme, name).width(UiLength::Fill))
        .children(more)
}

fn under_head(theme: &Theme, fields: Vec<Element>) -> Element {
    column()
        .width(UiLength::Fill)
        .flex_shrink(0.0)
        .padding(EdgeInsets {
            top: 0.0,
            ..EdgeInsets::symmetric(PANEL_MARGIN, theme.spacing.lg)
        })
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

/// The components of `object`, pinned ones first, then the rest by name.
fn shown_components(state: &EditorAppState, object: GameObject) -> Vec<(Uuid, PinState)> {
    let present = component_type_uuids(state, object);
    let types = state.session.game.registries.types();
    let named = present
        .into_iter()
        .filter_map(|uuid| Some((uuid, type_display_name(&types, uuid)?)));
    let order = state.pinned_components.order(named);
    let pins = state.pinned_components.states(&order);
    order.into_iter().zip(pins).collect()
}

/// Moves the effects of the volume `object` into a new profile asset that the
/// volume then uses, as one undo step.
fn create_profile(state: &mut EditorAppState, object: GameObject) {
    state.session.flush_pending_inspector_value_edits();
    let edit = PostProcessProfileInspector::create_from_volume_with_dialog(
        &mut state.session.game,
        object,
        state.pick_file,
    );
    if let Some(edit) = edit {
        state.session.commit_scene_edit(edit);
    }
}

impl PanelInspector {
    /// Draws the inspector of an asset, or of a node or a transition of an animation
    /// graph.
    fn egui_panel(ui: &mut Ui, state: &mut EditorAppState) {
        egui::ScrollArea::both()
            .auto_shrink([true, true])
            .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
            .show(ui, |ui| {
                egui::Frame {
                    fill: ui.style().visuals.panel_fill,
                    inner_margin: DesignTokens::panel_margin(),
                    ..Default::default()
                }
                .show(ui, |ui| {
                    re_ui::list_item::list_item_scope(ui, "inspector_scope", |ui| {
                        Self::egui_selection(ui, state);
                    });
                    ui.allocate_space(ui.available_size());
                });
            });
    }

    fn egui_selection(ui: &mut Ui, state: &mut EditorAppState) {
        if let Some(asset_id) = state.session.selection.first(SelectionType::Asset) {
            Self::asset_ui(ui, state, asset_id);
        } else if let SelectionType::AnimationNode(asset_id) = state.session.selection.ty() {
            Self::animation_node_ui(ui, state, asset_id);
        } else if let SelectionType::AnimationTransition(asset_id) = state.session.selection.ty() {
            Self::animation_transition_ui(ui, state, asset_id);
        }
    }

    fn asset_ui(ui: &mut Ui, state: &mut EditorAppState, asset_id: Uuid) {
        let asset_registry = state.session.game.registries.asset_registry().clone();
        let Some(asset_meta) = asset_registry.asset_meta_from_id(asset_id) else {
            return;
        };
        let Some(inspector) = state
            .inspector_registry
            .asset_inspector_lookup(asset_meta.type_uuid)
        else {
            return;
        };

        let audio_preview = Cell::new(None);
        let header_id = Id::new(asset_id);
        ListItem::new()
            .interactive(true)
            .force_background(re_ui::design_tokens().section_collapsing_header_color())
            .show_hierarchical_with_children_unindented(
                ui,
                header_id,
                true,
                LabelContent::new(asset_meta.name.to_string())
                    .truncate(true)
                    .always_show_buttons(true)
                    .with_buttons(|ui| {
                        let popup_id = header_id.with("popup");
                        let res = ui.small_icon_button(&re_ui::icons::MORE);
                        if res.clicked() {
                            ui.memory_mut(|mem| mem.open_popup(popup_id))
                        }
                        ui.list_item_popup(popup_id, &res, 0.0, |ui| {
                            if ui
                                .list_item()
                                .show_flat(ui, LabelContent::new("Save"))
                                .clicked()
                            {
                                asset_registry.persist(asset_id);
                            }
                        });
                        res
                    }),
                |ui| {
                    let thumbnails = state.thumbnails.handle();
                    let ctx = AssetInspectorContext {
                        game: &state.session.game,
                        thumbnails: Some(&thumbnails),
                        audio_preview: &audio_preview,
                        asset_id,
                    };
                    // Asset edits apply to the loaded asset and are not undoable.
                    inspector.show_inspector(ui, &ctx);
                },
            );
        state.view.audio_preview = audio_preview.get();
    }

    fn animation_node_ui(ui: &mut Ui, state: &mut EditorAppState, asset_id: Uuid) {
        let Some(id) = state.session.selection.iter().next() else {
            return;
        };
        if let Ok(graph_ref) = state
            .session
            .game
            .registries
            .assets()
            .load_by_id::<AnimationGraph>(asset_id)
        {
            let mut graph = graph_ref.write();
            let asset_registry = state.session.game.registries.assets();
            AnimationGraphInspector::node(ui, asset_registry, &mut graph, id);
        }
    }

    fn animation_transition_ui(ui: &mut Ui, state: &mut EditorAppState, asset_id: Uuid) {
        let Some(id) = state.session.selection.iter().next() else {
            return;
        };
        if let Ok(graph_ref) = state
            .session
            .game
            .registries
            .assets()
            .load_by_id::<AnimationGraph>(asset_id)
        {
            let mut graph = graph_ref.write();
            AnimationGraphInspector::transition(ui, &mut graph, id);
        }
    }
}
