//! The fields of the inspector: numbers, text, colors and lists to choose from.

use calyx_engine::assets::{AssetMeta, AssetRegistry};
use calyx_engine::math::Color;
use calyx_engine::reflect::{AttributeValue, NamedField};
use calyx_engine::scene::{GameObject, GameObjectRef, SceneView};
use calyx_engine::ui::{
    container, image, row, AlignItems, Border, ColorField, ColorPicker, Combobox, CornerRadius,
    Element, ListOption, NumberField, OptionList, TextField, Theme, UiColor, UiCursor, UiFrame,
    UiLength, UiPoint, VectorField,
};
use nalgebra::SVector;
use uuid::Uuid;

use super::InspectorUi;
use crate::reflect_ui::type_inspector::InspectorResponse;
use crate::thumbnail::ThumbnailRequest;
use crate::ui::theme::{
    self, action, check_box, icon, option_room, CONTROL_HEIGHT, FIELD_ICON, FIELD_THUMBNAIL,
    FIELD_THUMBNAIL_CORNER, KIND_WIDTH, POPUP_MOTION, VECTOR_PART,
};
use crate::ui::OBJECT;

/// What the image key of an asset's thumbnail starts with, before the asset's id.
pub const THUMBNAIL: &str = "thumbnail:";
/// The decimals a number can have, unless its step needs more.
const DECIMALS: usize = 3;

/// How the user changes a number.
#[derive(Clone, Copy, Debug)]
pub struct Number {
    /// How much it changes for each point of a drag.
    pub step: f64,
    pub min: f64,
    pub max: f64,
    pub whole: bool,
    /// What follows it, such as the sign for degrees.
    pub unit: &'static str,
}

impl Number {
    pub fn step(step: f64) -> Self {
        Self {
            step,
            min: f64::NEG_INFINITY,
            max: f64::INFINITY,
            whole: false,
            unit: "",
        }
    }

    /// Steps of `step` degrees.
    pub fn degrees(step: f64) -> Self {
        Self {
            unit: "°",
            ..Self::step(step)
        }
    }

    pub fn range(self, min: f64, max: f64) -> Self {
        Self { min, max, ..self }
    }

    /// What the `speed`, `min`, `max` and `unit` attributes of `field` say, with `step`
    /// for a field without a speed.
    pub fn of_field(field: Option<&NamedField>, step: f64) -> Self {
        let attribute = |name: &str| match field?.attr(name)? {
            AttributeValue::Float(value) => Some(value),
            AttributeValue::Integer(value) => Some(value as f64),
            _ => None,
        };
        let unit = match field.and_then(|field| field.attr("unit")) {
            Some(AttributeValue::String(unit)) => unit,
            _ => "",
        };
        Self {
            unit,
            ..Self::step(attribute("speed").unwrap_or(step))
        }
        .range(
            attribute("min").unwrap_or(f64::NEG_INFINITY),
            attribute("max").unwrap_or(f64::INFINITY),
        )
    }

    /// `value` within the range.
    pub fn limit(self, value: f32) -> f32 {
        f64::from(value).max(self.min).min(self.max) as f32
    }

    fn decimals(self) -> usize {
        if self.whole {
            return 0;
        }
        // One more than the step has, as Shift makes steps ten times finer.
        let of_step = (-self.step.log10()).ceil().max(0.0) as usize;
        (of_step + 1).max(DECIMALS)
    }
}

/// A field that shows what is chosen and opens a list to choose from.
#[derive(Default)]
pub struct Picker {
    pub label: String,
    pub leading: Option<Leading>,
    /// The ids of the chosen options.
    pub chosen: Vec<String>,
    /// Whether the list stays open after a pick.
    pub multiple: bool,
}

/// What a field shows before its label.
pub enum Leading {
    /// The thumbnail of the asset with this id.
    Thumbnail(Uuid),
    Icon(&'static str),
}

impl Leading {
    fn build(self, theme: &Theme) -> Element {
        match self {
            Self::Thumbnail(asset) => thumbnail(asset),
            Self::Icon(name) => icon(name, FIELD_ICON, theme.colors.primary.color).flex_shrink(0.0),
        }
    }
}

/// The report of a field whose edit goes on until it says that it ended.
fn edit(changed: bool, ended: bool) -> InspectorResponse {
    InspectorResponse {
        changed,
        drag_started: changed && !ended,
        drag_stopped: ended,
    }
}

impl InspectorUi<'_> {
    /// A button with `label` over the width of its place. Returns whether it was clicked.
    pub fn button(&mut self, label: &str) -> bool {
        let (id, disabled) = (self.id().to_owned(), self.disabled);
        self.add(|ui, _| {
            action(ui.theme(), label)
                .id(&*id)
                .width(UiLength::Fill)
                .disabled(disabled)
        });
        self.frame().is_some_and(|frame| frame.clicked(&*id))
    }

    /// The controls that `show` adds, which say what kind of value the control after them
    /// takes.
    pub fn kind(&mut self, show: impl FnOnce(&mut Self)) {
        let controls = self.elements_of(show);
        self.add(|_, _| {
            row()
                .width(UiLength::Px(KIND_WIDTH))
                .flex_shrink(0.0)
                .children(controls)
        });
    }

    pub fn toggle(&mut self, on: &mut bool) {
        let (id, disabled) = (self.id().to_owned(), self.disabled);
        self.add(|ui, _| {
            let toggle = check_box("", *on).id(&*id).disabled(disabled);
            row()
                .height(UiLength::Px(CONTROL_HEIGHT))
                .align_items(AlignItems::Center)
                .child(option_room(ui.theme(), toggle))
        });
        if self.frame().is_some_and(|frame| frame.clicked(&*id)) {
            *on = !*on;
            self.report_change();
        }
    }

    /// The number the user gave the field that shows `value`.
    pub fn number(&mut self, value: f64, number: Number) -> Option<f64> {
        let (id, disabled) = (self.id().to_owned(), self.disabled);
        self.add(|ui, _| {
            let theme = ui.theme();
            let field = NumberField::new(&*id, value)
                .step(number.step)
                .min(number.min)
                .max(number.max)
                .decimals(number.decimals())
                .unit(number.unit);
            theme::field(theme, field.build()).disabled(disabled)
        });
        let frame = self.frame()?;
        let changed = frame.number(&*id);
        self.report(edit(changed.is_some(), frame.edit_ended(&*id)));
        changed
    }

    pub fn float(&mut self, value: &mut f32, number: Number) {
        if let Some(changed) = self.number(f64::from(*value), number) {
            *value = changed as f32;
        }
    }

    /// The parts of a vector side by side, each as `number` says, below the name where the
    /// inspector is narrow. Returns whether the user changed one.
    pub fn vector<const N: usize>(&mut self, value: &mut SVector<f32, N>, number: Number) -> bool {
        let (id, disabled) = (self.id().to_owned(), self.disabled);
        let numbers: [f64; N] = std::array::from_fn(|axis| f64::from(value[axis]));
        self.needs(VECTOR_PART * N as f32);
        self.add(|ui, _| {
            VectorField::new(&*id, &numbers)
                .step(number.step)
                .range(number.min..=number.max)
                .decimals(number.decimals())
                .unit(number.unit)
                .disabled(disabled)
                .build(ui.theme())
                .width(UiLength::Fill)
                .height(UiLength::Px(CONTROL_HEIGHT))
        });
        let Some(frame) = self.frame() else {
            return false;
        };
        let changed = frame.vector(&*id, numbers);
        self.report(edit(changed.is_some(), frame.edit_ended(&*id)));
        if let Some(changed) = changed {
            for (part, number) in value.iter_mut().zip(changed) {
                *part = number as f32;
            }
        }
        changed.is_some()
    }

    /// One line of text. The edit ends when the field loses focus.
    pub fn text(&mut self, value: &mut String) {
        let (id, disabled) = (self.id().to_owned(), self.disabled);
        self.add(|ui, _| {
            let field = TextField::new(&*id, value.as_str()).build();
            theme::field(ui.theme(), field).disabled(disabled)
        });
        let Some(frame) = self.frame() else {
            return;
        };
        let Some(text) = frame.text(&*id) else {
            return;
        };
        let changed = text != value;
        if changed {
            text.clone_into(value);
        }
        self.report(edit(changed, !frame.response(&*id).focused));
    }

    /// Text to select and copy, not to change.
    pub fn fixed_text(&mut self, value: &str) {
        let id = self.id().to_owned();
        self.add(|ui, _| {
            let field = TextField::new(&*id, value).max_chars(0).build();
            theme::field(ui.theme(), field).text_color(ui.theme().colors.muted.on)
        });
    }

    pub fn color(&mut self, color: &mut Color) {
        let stored = |UiColor { r, g, b, a }| Color::from_rgba_unmultiplied(r, g, b, a);
        let picked = self.view().picked_color.as_ref();
        let picked = picked.filter(|(id, picked)| id == self.id() && stored(*picked) == *color);
        let shown = picked.map_or_else(
            || {
                let [r, g, b, a] = color.to_unmultiplied();
                UiColor::rgba(r, g, b, a)
            },
            |(_, picked)| *picked,
        );
        if let Some(picked) = self.pick_color(shown) {
            *color = stored(picked);
            let id = self.id().to_owned();
            if let Some(view) = self.view_mut() {
                view.picked_color = Some((id, picked));
            }
        }
    }

    /// The color the user gave the field that shows `color`.
    pub fn pick_color(&mut self, color: UiColor) -> Option<UiColor> {
        let (id, disabled) = (self.id().to_owned(), self.disabled);
        let picker = self.part("picker");
        self.add(|ui, view| {
            let field = theme::field(ui.theme(), ColorField::new(&*id, color).build());
            let open = view.popup(&picker).filter(|_| !disabled).map(|_| {
                let picker = ColorPicker::new(&*picker, color).build(ui);
                picker.enter(POPUP_MOTION).leave(POPUP_MOTION)
            });
            field.disabled(disabled).children(open)
        });
        let frame = self.frame()?;
        self.follow_popup(&id, &picker);
        let changed = frame.color(&*picker);
        self.report(edit(changed.is_some(), frame.edit_ended(&*picker)));
        changed
    }

    /// [`Self::pick_color`] for a value that is slow to change: the field shows the color
    /// the user drags, and returns it when they let go.
    pub fn pick_color_at_end(&mut self, color: UiColor) -> Option<UiColor> {
        let id = self.id().to_owned();
        let of_field = |draft: &(String, UiColor)| (draft.0 == id).then_some(draft.1);
        let draft = self.view().color_draft.as_ref().and_then(of_field);
        let picked = self.pick_color(draft.unwrap_or(color));
        let picker = self.part("picker");
        let frame = self.frame()?;
        let is_open = self.view().popup(&picker).is_some();
        let has_ended = frame.edit_ended(&*picker) || !is_open;
        let latest = picked.or(draft)?;
        let view = self.view_mut()?;
        view.color_draft = (!has_ended).then_some((id, latest));
        has_ended.then_some(latest)
    }

    /// Opens `popup` when the field `id` is clicked, and closes it when the user asks to.
    fn follow_popup(&mut self, id: &str, popup: &str) {
        let Some(frame) = self.frame() else {
            return;
        };
        let Some(view) = self.view_mut() else {
            return;
        };
        if frame.clicked(id) {
            view.open_popup(popup.to_owned(), UiPoint::ZERO);
        }
        if frame.close_requested(popup) {
            view.close_popup();
        }
    }

    /// The id of the option the user picked. `options` runs only while the list is open.
    pub fn pick(
        &mut self,
        picker: Picker,
        options: impl FnOnce(&Theme) -> Vec<ListOption>,
    ) -> Option<String> {
        let (id, disabled) = (self.id().to_owned(), self.disabled);
        let list = self.part("list");
        self.add(|ui, view| {
            let theme = ui.theme();
            let mut field = Combobox::new(&*id, picker.label).placeholder("None");
            if let Some(leading) = picker.leading {
                field = field.leading(leading.build(theme));
            }
            let open = view.popup(&list).filter(|_| !disabled).map(|_| {
                OptionList::new(&*list)
                    .options(options(theme))
                    .chosen(picker.chosen)
                    .multiple(picker.multiple)
                    .row_height(CONTROL_HEIGHT)
                    .build(ui)
                    .enter(POPUP_MOTION)
                    .leave(POPUP_MOTION)
            });
            theme::field(theme, field.build())
                .cursor(UiCursor::Hand)
                .disabled(disabled)
                .children(open)
        });
        let frame = self.frame()?;
        self.follow_popup(&id, &list);
        frame.picked(&*list).map(str::to_owned)
    }

    /// A field that opens a list of what can be added. Returns the id of the option the
    /// user picked. It is disabled unless `has_options`. `options` runs only while the list
    /// is open.
    pub fn add_field(
        &mut self,
        label: &str,
        has_options: bool,
        options: impl FnOnce() -> Vec<ListOption>,
    ) -> Option<Uuid> {
        let picked = self.value("add", label, |ui| {
            ui.disabled_if(!has_options, |ui| {
                let picker = Picker {
                    label: label.to_owned(),
                    leading: Some(Leading::Icon("plus")),
                    ..Default::default()
                };
                ui.pick(picker, |_| options())
            })
        })?;
        Uuid::parse_str(&picked).ok()
    }

    /// A field for one of a few `names`. Returns the place of another one the user picked.
    pub fn choice(&mut self, chosen: usize, names: &[&str]) -> Option<usize> {
        let picker = Picker {
            label: names.get(chosen).copied().unwrap_or_default().to_owned(),
            chosen: vec![chosen.to_string()],
            ..Default::default()
        };
        let options = |_: &Theme| {
            let names = names.iter().enumerate();
            names
                .map(|(index, name)| ListOption::new(index.to_string(), *name))
                .collect()
        };
        let picked = self.pick(picker, options)?.parse().ok()?;
        (picked != chosen).then_some(picked)
    }

    /// A field for one of the `options`, each with its name. A pick writes it to `value`.
    pub fn one_of<T: PartialEq + Clone, const N: usize>(
        &mut self,
        value: &mut T,
        options: [(T, &str); N],
    ) {
        let names = options.each_ref().map(|(_, name)| *name);
        let chosen = options.iter().position(|(option, _)| option == value);
        if let Some(picked) = self.choice(chosen.unwrap_or(N), &names) {
            if let Some((option, _)) = options.get(picked) {
                *value = option.clone();
                self.report_change();
            }
        }
    }

    /// A field for one of the assets of the type `type_uuid`, or none. Returns whether the
    /// user picked another one.
    pub fn asset(&mut self, id: &mut Uuid, type_uuid: Uuid, assets: &AssetRegistry) -> bool {
        self.asset_where(id, type_uuid, assets, |_| true)
    }

    /// [`Self::asset`] that offers only the assets that `is_offered` returns true for.
    pub fn asset_where(
        &mut self,
        id: &mut Uuid,
        type_uuid: Uuid,
        assets: &AssetRegistry,
        is_offered: impl Fn(&AssetMeta) -> bool,
    ) -> bool {
        let has_thumbnail = ThumbnailRequest::is_supported_asset_type(type_uuid);
        let mut picker = Picker {
            chosen: vec![id.to_string()],
            ..Default::default()
        };
        if self.frame().is_none() {
            if let Some(asset) = assets.asset_meta_from_id(*id) {
                picker.label = asset.display_name.clone();
                picker.leading = has_thumbnail.then_some(Leading::Thumbnail(*id));
            }
        }
        let options = |_: &Theme| {
            let mut found = Vec::new();
            assets.search_assets("", Some(type_uuid), &mut found);
            let none = ListOption::new(Uuid::nil().to_string(), "None");
            let offered = found.into_iter().filter(&is_offered);
            let options = offered.map(|asset| {
                let option = ListOption::new(asset.id.to_string(), asset.display_name);
                match has_thumbnail {
                    true => option.leading(thumbnail(asset.id)),
                    false => option,
                }
            });
            std::iter::once(none).chain(options).collect()
        };
        self.pick_id(id, picker, options)
    }

    /// A field for an object of the scene, or none. An object can also be dropped on it.
    pub fn object(&mut self, object: &mut GameObjectRef, scene: &SceneView) {
        let mut id = object.id();
        let named = scene.find(id).filter(|_| self.frame().is_none());
        let picker = Picker {
            label: named
                .map(|object| object_name(scene, object))
                .unwrap_or_default(),
            chosen: vec![id.to_string()],
            ..Default::default()
        };
        let options = |_: &Theme| {
            let none = ListOption::new(Uuid::nil().to_string(), "None");
            let objects = scene.objects().map(|object| {
                let id = scene.uuid(object).to_string();
                ListOption::new(id, object_name(scene, object))
            });
            std::iter::once(none).chain(objects).collect()
        };
        let takes_drops = !self.disabled;
        let mut changed = false;
        let field = self.elements_of(|ui| changed = ui.pick_id(&mut id, picker, options));
        self.add(|ui, view| {
            let border = match takes_drops && view.dragged_object.is_some() {
                true => Border::solid(ui.theme().colors.ring, ui.theme().borders.thin),
                false => Border::none(),
            };
            let field = field.into_iter().map(|field| {
                let kinds = takes_drops.then_some(OBJECT);
                field.border(border).accept_drops(kinds)
            });
            container().width(UiLength::Fill).children(field)
        });
        let is_dropped = |frame: &UiFrame| frame.dropped_on(self.id()).is_some();
        let dropped = self.view().dragged_object;
        let dropped = dropped.filter(|_| self.frame().is_some_and(is_dropped));
        if let Some(dropped) = dropped.filter(|dropped| *dropped != id) {
            id = dropped;
            changed = true;
            self.report_change();
        }
        if changed {
            *object = GameObjectRef::new(id);
        }
    }

    /// [`Self::pick`] for options whose ids are UUIDs. Returns whether `id` changed.
    pub fn pick_id(
        &mut self,
        id: &mut Uuid,
        picker: Picker,
        options: impl FnOnce(&Theme) -> Vec<ListOption>,
    ) -> bool {
        let picked = self.pick(picker, options);
        let picked = picked.and_then(|picked| Uuid::parse_str(&picked).ok());
        let Some(picked) = picked.filter(|picked| picked != id) else {
            return false;
        };
        *id = picked;
        self.report_change();
        true
    }
}

/// An object's name, or its id while the scene cannot read names, as during an edit of a
/// [`ComponentID`](calyx_engine::component::ComponentID).
fn object_name(scene: &SceneView, object: GameObject) -> String {
    scene
        .name(object)
        .unwrap_or_else(|| scene.uuid(object).to_string())
}

/// The thumbnail of an asset, which shows nothing until it is made.
fn thumbnail(asset: Uuid) -> Element {
    let side = UiLength::Px(FIELD_THUMBNAIL);
    image(format!("{THUMBNAIL}{asset}"))
        .width(side)
        .height(side)
        .radius(CornerRadius::all(FIELD_THUMBNAIL_CORNER))
        .flex_shrink(0.0)
}
