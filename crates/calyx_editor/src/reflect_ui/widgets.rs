use calyx_engine::assets::texture::Texture;
use calyx_engine::assets::{Asset, AssetAccess, AssetMeta, AssetRef, AssetRegistry};
use calyx_engine::utils::TypeUuid;
use egui;
use egui::{DragValue, Id, Response, Ui, WidgetText};
use re_ui::list_item::ListVisuals;
use re_ui::UiExt;
use uuid::Uuid;

use crate::thumbnail::{ThumbnailHandle, ThumbnailPriority, ThumbnailRequest};

/// Side of the thumbnail beside an asset selector's selected value, in points.
const ASSET_SELECT_THUMBNAIL_SIZE: f32 = 18.0;
/// Side of the thumbnail beside each entry of an open asset selector, in points.
const ASSET_SELECT_ENTRY_THUMBNAIL_SIZE: f32 = 24.0;

pub struct Widgets;

/// A searchable selector's search text, and whether its search field takes
/// focus on the next frame. Each selector keeps its own in egui's memory,
/// keyed by its widget id.
#[derive(Clone, Default)]
pub(crate) struct SearchSelectState {
    search: String,
    should_request_focus: bool,
}

impl SearchSelectState {
    /// The state of the selector whose widget id is `id`.
    fn load(ctx: &egui::Context, id: Id) -> Self {
        ctx.data(|data| data.get_temp(id.with("search_select")))
            .unwrap_or_default()
    }

    /// Keeps `self` as the state of the selector whose widget id is `id`.
    fn store(self, ctx: &egui::Context, id: Id) {
        ctx.data_mut(|data| data.insert_temp(id.with("search_select"), self));
    }

    pub(crate) fn open(&mut self) {
        self.search.clear();
        self.should_request_focus = true;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetSelectorFilter {
    Texture2D,
}

#[allow(dead_code)]
impl Widgets {
    pub fn asset_select_t<T: Asset + TypeUuid>(
        ui: &mut Ui,
        registry: &AssetRegistry,
        thumbnails: Option<&ThumbnailHandle>,
        id: impl std::hash::Hash,
        type_uuid: Option<Uuid>,
        value: &mut AssetRef<T>,
    ) -> Response {
        let res = Self::asset_select(ui, registry, thumbnails, id, type_uuid, value.id_mut());
        if res.changed() {
            value.clear_cache();
        }
        res
    }

    pub fn asset_select_t_filtered<T: Asset + TypeUuid>(
        ui: &mut Ui,
        registry: &AssetRegistry,
        thumbnails: Option<&ThumbnailHandle>,
        id: impl std::hash::Hash,
        type_uuid: Option<Uuid>,
        filters: &[AssetSelectorFilter],
        value: &mut AssetRef<T>,
    ) -> Response {
        let res = Self::asset_select_filtered(
            ui,
            registry,
            thumbnails,
            id,
            type_uuid,
            filters,
            value.id_mut(),
        );
        if res.changed() {
            value.clear_cache();
        }
        res
    }

    pub fn asset_select(
        ui: &mut Ui,
        registry: &AssetRegistry,
        thumbnails: Option<&ThumbnailHandle>,
        id: impl std::hash::Hash,
        type_uuid: Option<Uuid>,
        value: &mut Uuid,
    ) -> Response {
        Self::asset_select_filtered(ui, registry, thumbnails, id, type_uuid, &[], value)
    }

    pub fn asset_select_filtered(
        ui: &mut Ui,
        registry: &AssetRegistry,
        thumbnails: Option<&ThumbnailHandle>,
        id: impl std::hash::Hash,
        type_uuid: Option<Uuid>,
        filters: &[AssetSelectorFilter],
        value: &mut Uuid,
    ) -> Response {
        let id = ui.make_persistent_id(id);
        let mut state = SearchSelectState::load(ui.ctx(), id);
        let asset_meta = registry.asset_meta_from_id(*value);
        let mut changed = false;
        let thumbnails = Self::asset_select_thumbnails(thumbnails, type_uuid);

        let selected_text = asset_meta
            .as_ref()
            .map(|meta| meta.display_name.clone())
            .unwrap_or("None".into());
        let show_combo = |ui: &mut Ui| {
            egui::ComboBox::from_id_salt(id)
                .truncate()
                .width(100.0)
                .selected_text(selected_text)
                .show_ui(ui, |ui| {
                    Self::search_select_contents(ui, id, &mut state, |ui, search| {
                        let mut assets = Vec::new();
                        registry.search_assets(search, type_uuid, &mut assets);
                        assets.retain(|asset| {
                            filters
                                .iter()
                                .all(|filter| Self::asset_matches_filter(registry, asset, *filter))
                        });
                        if search.is_empty() {
                            changed |= ui.selectable_value(value, Uuid::nil(), "None").changed();
                        }
                        for asset in assets {
                            let Some(thumbnails) = thumbnails.as_ref() else {
                                changed |= ui
                                    .selectable_value(value, asset.id, asset.display_name)
                                    .changed();
                                continue;
                            };
                            ui.horizontal(|ui| {
                                Self::asset_thumbnail(
                                    ui,
                                    registry,
                                    thumbnails,
                                    Some(asset.id),
                                    ASSET_SELECT_ENTRY_THUMBNAIL_SIZE,
                                    ThumbnailPriority::High,
                                );
                                changed |= ui
                                    .selectable_value(value, asset.id, asset.display_name)
                                    .changed();
                            });
                        }
                    });
                })
                .response
        };
        let mut res = match thumbnails.as_ref() {
            Some(thumbnails) => {
                let selected_id = asset_meta.as_ref().map(|meta| meta.id);
                ui.horizontal(|ui| {
                    Self::asset_thumbnail(
                        ui,
                        registry,
                        thumbnails,
                        selected_id,
                        ASSET_SELECT_THUMBNAIL_SIZE,
                        ThumbnailPriority::Normal,
                    );
                    show_combo(ui)
                })
                .inner
            }
            None => show_combo(ui),
        };
        if res.clicked() {
            state.open();
        }
        state.store(ui.ctx(), id);
        if changed {
            res.mark_changed();
        }
        res
    }

    /// The thumbnail handle an asset selector for `type_uuid` draws with:
    /// `thumbnails`, or `None` when that asset type has no thumbnails.
    fn asset_select_thumbnails(
        thumbnails: Option<&ThumbnailHandle>,
        type_uuid: Option<Uuid>,
    ) -> Option<&ThumbnailHandle> {
        if type_uuid.is_some_and(|type_uuid| !ThumbnailRequest::is_supported_asset_type(type_uuid))
        {
            return None;
        }
        thumbnails
    }

    /// Allocates a `size` square and, when it is on screen, requests and draws
    /// the thumbnail of `asset_id` in it with its loading or fallback state.
    /// Space is allocated even without an asset so rows stay aligned.
    fn asset_thumbnail(
        ui: &mut Ui,
        registry: &AssetRegistry,
        thumbnails: &ThumbnailHandle,
        asset_id: Option<Uuid>,
        size: f32,
        priority: ThumbnailPriority,
    ) {
        let (rect, response) =
            ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::hover());
        let Some(asset_id) = asset_id else {
            return;
        };
        if !ui.is_rect_visible(rect) {
            return;
        }
        let view = thumbnails.view_for_asset(registry, asset_id, priority);
        view.paint(
            ui,
            rect,
            egui::include_image!("../../../../resources/icons/body_dark.png"),
        );
        if let Some(text) = view.hover_text() {
            response.on_hover_text(text);
        }
    }

    pub(crate) fn search_select_contents(
        ui: &mut Ui,
        id: impl std::hash::Hash,
        state: &mut SearchSelectState,
        add_options: impl FnOnce(&mut Ui, &str),
    ) {
        let id = ui.make_persistent_id(id);
        let search_id = id.with("search");
        ui.add_space(1.0);
        let search_response = egui::TextEdit::singleline(&mut state.search)
            .id(search_id)
            .hint_text("Filter by name")
            .show(ui);
        if state.should_request_focus {
            search_response.response.request_focus();
            state.should_request_focus = false;
        }
        ui.add_space(6.0);
        add_options(ui, state.search.as_str());
    }

    /// Applies lightweight selector-side asset constraints without forcing asset
    /// loads from the UI path. File-backed `Texture` assets currently rely on
    /// the importer invariant that image files produce single-sample 2D
    /// textures; if file-backed 3D, array, cube, or multisampled textures are
    /// introduced, this should use imported metadata instead of `path` alone.
    fn asset_matches_filter(
        registry: &AssetRegistry,
        asset: &AssetMeta,
        filter: AssetSelectorFilter,
    ) -> bool {
        match filter {
            AssetSelectorFilter::Texture2D => Self::asset_is_texture_2d(registry, asset),
        }
    }

    fn asset_is_texture_2d(registry: &AssetRegistry, asset: &AssetMeta) -> bool {
        if asset.type_uuid != Texture::type_uuid() {
            return false;
        }
        if asset.path.is_some() {
            return true;
        }
        registry
            .loaded_by_id::<Texture>(asset.id)
            .map(|texture| texture.read().is_2d())
            .unwrap_or(false)
    }

    /// The parts of a vector side by side. Returns whether one changed.
    pub fn drag_floatn(ui: &mut Ui, speed: f32, value: &mut [f32]) -> bool {
        ui.horizontal_centered(|ui| {
            value.iter_mut().fold(false, |changed, value| {
                changed | ui.add(DragValue::new(value).speed(speed)).changed()
            })
        })
        .inner
    }

    pub fn inspector_prop_value<F: FnOnce(&mut Ui, ListVisuals)>(
        ui: &mut Ui,
        text: impl Into<WidgetText>,
        add_value_contents: F,
    ) {
        ui.list_item_flat_noninteractive(
            re_ui::list_item::PropertyContent::new(text).value_fn(add_value_contents),
        );
    }
}

#[cfg(test)]
mod tests;
