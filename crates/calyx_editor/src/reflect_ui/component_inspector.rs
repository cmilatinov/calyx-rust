//! Reflection-driven sections of the inspector, one for each component.
//!
//! A section shows a component with its type inspector, or, without one, field
//! by field from its registered type info: nested structs, lists and the
//! fields' own type inspectors, with fields that name a `group` gathered into
//! sections of their own. An enum with only unit variants and no type inspector
//! is a choice of its variants. A component that can be disabled has a switch
//! left of its name, and its fields are read-only while it is off. The menu of
//! the head offers removing the component; the caller applies that and the
//! switch.

use calyx_engine::component::{ComponentID, ComponentTransform};
use calyx_engine::reflect::type_registry::TypeRegistry;
use calyx_engine::reflect::{
    AttributeValue, EnumInfo, EnumVariantInfo, ListInfo, NamedField, Reflect, ReflectDefault,
    ReflectList, StructInfo, TypeInfo,
};
use calyx_engine::utils::TypeUuid;
use convert_case::{Case, Casing};
use std::collections::HashMap;
use uuid::Uuid;

use super::inspector_registry::InspectorRegistry;
use super::inspector_ui::{ElementEdit, InspectorUi, SectionHead};
use super::pinned_components::{PinEdit, PinState};
use super::slot::Slot;
use super::type_inspector::{InspectorContext, InspectorResponse, TypeInspector};

/// Makes `edit` to `list`. `default` makes a new element. Returns whether the
/// list changed.
fn edit_list(
    list: &mut dyn ReflectList,
    edit: ElementEdit,
    default: Option<&ReflectDefault>,
) -> bool {
    match edit {
        ElementEdit::Add => default.is_some_and(|default| list.push(default.default()).is_ok()),
        ElementEdit::Remove(index) => list.remove(index).is_some(),
        ElementEdit::Move { from, to } => {
            let Some(element) = list.remove(from) else {
                return false;
            };
            match list.insert(to, element) {
                Ok(()) => true,
                Err(element) => {
                    // Out of range: put the element back where it was.
                    let _ = list.insert(from, element);
                    false
                }
            }
        }
    }
}

/// How a list's elements are labelled: `"{prefix} {index + base}"`.
///
/// A list field picks its own with the `element_label` and `element_base`
/// reflect attributes, as the Outline effect's styles do
/// (`#[reflect_attr(element_label = "Style", element_base = 1)]`) to match
/// the 1-based `outline_style` materials pick them by; any other list shows
/// "Element 0", "Element 1", and so on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ElementLabel {
    prefix: &'static str,
    base: usize,
}

impl Default for ElementLabel {
    fn default() -> Self {
        Self {
            prefix: "Element",
            base: 0,
        }
    }
}

impl ElementLabel {
    /// The labels `field`'s attributes ask for, or the default.
    fn of_field(field: &NamedField) -> Self {
        let mut label = Self::default();
        if let Some(AttributeValue::String(prefix)) = field.attrs.get("element_label") {
            label.prefix = prefix;
        }
        if let Some(AttributeValue::Integer(base)) = field.attrs.get("element_base") {
            label.base = (*base).max(0) as usize;
        }
        label
    }

    /// The label of the element at `index`.
    fn text(self, index: usize) -> String {
        format!("{} {}", self.prefix, index + self.base)
    }
}

/// One entry of a struct's field list as the inspector lays it out.
enum FieldSection<'a> {
    /// A field outside any group.
    Field(&'a NamedField),
    /// A group's fields, in declaration order.
    Group(&'static str, Vec<&'a NamedField>),
}

/// Lays out `info`'s fields in declaration order, each group gathered into
/// one section at the position of its first field.
fn field_sections(info: &StructInfo) -> Vec<FieldSection<'_>> {
    let mut sections = Vec::new();
    let mut groups = HashMap::new();
    for field in info.fields.values() {
        let Some(group) = field.group() else {
            sections.push(FieldSection::Field(field));
            continue;
        };
        match groups.get(group) {
            Some(&index) => {
                if let FieldSection::Group(_, fields) = &mut sections[index] {
                    fields.push(field);
                }
            }
            None => {
                groups.insert(group, sections.len());
                sections.push(FieldSection::Group(group, vec![field]));
            }
        }
    }
    sections
}

/// What the user did to a component in one frame.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ComponentResponse {
    /// What its fields did to it.
    pub edit: InspectorResponse,
    /// Whether the menu asked to remove it.
    pub remove: bool,
    /// The pin edit the menu asked for.
    pub pin: Option<PinEdit>,
    /// The state its switch was set to.
    pub enabled: Option<bool>,
}

/// An item in the menu of a component.
#[derive(Clone, Copy)]
enum MenuEntry {
    Pin(PinEdit),
    Remove,
    Action(fn(&mut dyn Reflect)),
}

/// Shows components with the type inspectors of `registry`, falling back to
/// their reflected fields.
#[derive(Copy, Clone)]
pub struct ComponentInspector<'a> {
    registry: &'a InspectorRegistry,
}

impl<'a> ComponentInspector<'a> {
    pub fn new(registry: &'a InspectorRegistry) -> Self {
        Self { registry }
    }

    /// Shows the component `value` as a section. `pin` says whether it is
    /// pinned and which pin edits its menu offers, or is `None` for a value
    /// that is no component of an object, such as an effect of a
    /// post-processing profile. `enabled` is the component's enabled state, or
    /// `None` for one that cannot be disabled, which has no switch.
    pub fn show(
        &self,
        ui: &mut InspectorUi,
        ctx: &InspectorContext,
        value: &mut Slot,
        pin: Option<PinState>,
        enabled: Option<bool>,
    ) -> ComponentResponse {
        let type_uuid = value.get().uuid();
        let name = display_name(&ctx.assets.types(), value.get());
        let inspector = self.registry.type_inspector_lookup(type_uuid);
        let menu = menu_entries(type_uuid, pin, inspector);
        let head = SectionHead {
            name,
            enabled,
            pinned: pin.is_some_and(|pin| pin.pinned),
            menu: menu.iter().map(|(name, _)| *name).collect(),
        };
        let key = type_uuid.to_string();
        let shown = ui.value(&key, name, |ui| {
            ui.section(head, |ui| match inspector {
                Some(inspector) => inspector.show(ui, ctx, value),
                None => self.show_fields(ui, ctx, value),
            })
        });
        let mut response = ComponentResponse {
            enabled: shown.enabled,
            ..Default::default()
        };
        match shown.picked.and_then(|index| menu.get(index)) {
            Some((_, MenuEntry::Pin(edit))) => response.pin = Some(*edit),
            Some((_, MenuEntry::Remove)) => response.remove = true,
            Some((_, MenuEntry::Action(run))) => {
                if let Some(value) = value.edited() {
                    run(value);
                    ui.report_change();
                }
            }
            None => {}
        }
        response.edit = ui.take_response();
        response
    }

    /// Shows the fields of `value` from its registered struct info, or nothing
    /// for a type that is not a registered struct.
    pub fn show_fields(&self, ui: &mut InspectorUi, ctx: &InspectorContext, value: &mut Slot) {
        let types = ctx.assets.types();
        if let Some(TypeInfo::Struct(info)) = types.type_info_by_id(value.get().uuid()) {
            self.show_struct(ui, ctx, value, info);
        }
    }

    fn show_struct(
        &self,
        ui: &mut InspectorUi,
        ctx: &InspectorContext,
        value: &mut Slot,
        info: &StructInfo,
    ) {
        for section in field_sections(info) {
            match section {
                FieldSection::Field(field) => self.show_field(ui, ctx, value, info, field),
                FieldSection::Group(group, fields) => {
                    // Its fields keep the ids they have without a group.
                    ui.group(group, |ui| {
                        for field in fields {
                            self.show_field(ui, ctx, value, info, field);
                        }
                    });
                }
            }
        }
    }

    /// Shows `field` of `owner`, which is of the type `info`.
    fn show_field(
        &self,
        ui: &mut InspectorUi,
        ctx: &InspectorContext,
        owner: &mut Slot,
        info: &StructInfo,
        field: &NamedField,
    ) {
        let Some(mut value) = owner.field(field) else {
            return;
        };
        let ctx = InspectorContext {
            type_info: info,
            field_name: Some(field.name),
            ..*ctx
        };
        ui.value(field.name, &field_display_name(field), |ui| {
            self.show_value(ui, &ctx, &mut value, ElementLabel::of_field(field));
        });
    }

    /// Shows the value at hand under its name. `labels` names its elements if it is a
    /// list.
    fn show_value(
        &self,
        ui: &mut InspectorUi,
        ctx: &InspectorContext,
        value: &mut Slot,
        labels: ElementLabel,
    ) {
        let types = ctx.assets.types();
        let type_uuid = value.get().uuid();
        if let Some(inspector) = self.registry.type_inspector_lookup(type_uuid) {
            if inspector.draws_own_rows() {
                inspector.show(ui, ctx, value);
            } else {
                ui.row(|ui| inspector.show(ui, ctx, value));
            }
            return;
        }
        match types.type_info_by_id(type_uuid) {
            Some(TypeInfo::Struct(info)) => {
                ui.fold(|_| {}, |ui| self.show_struct(ui, ctx, value, info))
            }
            Some(TypeInfo::List(info)) => self.show_list(ui, ctx, value, Some(info), labels),
            Some(TypeInfo::Enum(info))
                if info.is_unit_only() && value.get().as_enum().is_some() =>
            {
                ui.row(|ui| show_unit_enum(ui, value, info));
            }
            // An inner list type that no field registered still shows its elements.
            None if value.get().as_list().is_some() => self.show_list(ui, ctx, value, None, labels),
            _ => ui.row(|ui| ui.note(value.get().type_name_short())),
        }
    }

    /// Shows a list with the number of its elements, a button that adds one, and the
    /// elements, which the user can remove and drag by their names. Each of these is one
    /// undo step. Without `info` the type of the elements is unknown, so that the list
    /// cannot grow.
    fn show_list(
        &self,
        ui: &mut InspectorUi,
        ctx: &InspectorContext,
        value: &mut Slot,
        info: Option<&ListInfo>,
        labels: ElementLabel,
    ) {
        let types = ctx.assets.types();
        let default = info.and_then(|info| types.trait_meta(info.element.type_uuid));
        let count = value.get().as_list().map_or(0, |list| list.len());
        let (mut added, mut edit) = (false, None);
        ui.fold(
            |ui| added = ui.list_tools(count, default.is_some()),
            |ui| {
                for index in 0..count {
                    let Some(mut element) = value.element(index) else {
                        continue;
                    };
                    let asked = ui.list_element(index, &labels.text(index), |ui| {
                        self.show_value(ui, ctx, &mut element, ElementLabel::default());
                    });
                    edit = edit.or(asked);
                }
            },
        );
        let edit = edit.or(added.then_some(ElementEdit::Add));
        let list = value.edited().and_then(|value| value.as_list_mut());
        if let Some((list, edit)) = list.zip(edit) {
            if edit_list(list, edit, default) {
                ui.report_change();
            }
        }
    }
}

/// The items in the menu of a component of the type `type_uuid`.
fn menu_entries(
    type_uuid: Uuid,
    pin: Option<PinState>,
    inspector: Option<&dyn TypeInspector>,
) -> Vec<(&'static str, MenuEntry)> {
    let mut entries = Vec::new();
    match pin {
        Some(pin) if pin.pinned => {
            entries.push(("Unpin", MenuEntry::Pin(PinEdit::Unpin)));
            if pin.can_move_up {
                entries.push(("Move up", MenuEntry::Pin(PinEdit::MoveUp)));
            }
            if pin.can_move_down {
                entries.push(("Move down", MenuEntry::Pin(PinEdit::MoveDown)));
            }
        }
        Some(_) => entries.push(("Pin to top", MenuEntry::Pin(PinEdit::Pin))),
        None => {}
    }
    // Every object keeps these two.
    let is_kept = [ComponentID::type_uuid(), ComponentTransform::type_uuid()].contains(&type_uuid);
    if !is_kept {
        entries.push(("Remove", MenuEntry::Remove));
    }
    let actions = inspector.map_or(&[][..], |inspector| inspector.actions());
    entries.extend(
        actions
            .iter()
            .map(|action| (action.name, MenuEntry::Action(action.run))),
    );
    entries
}

/// A choice of the variants of `info`, in declaration order.
fn show_unit_enum(ui: &mut InspectorUi, value: &mut Slot, info: &EnumInfo) {
    let Some(current) = value.get().as_enum().map(|value| value.variant_name()) else {
        return;
    };
    let names: Vec<String> = info.variants.iter().map(variant_display_name).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let chosen = info.variants.iter().position(|it| it.name == current);
    let Some(picked) = ui.choice(chosen.unwrap_or(names.len()), &names) else {
        return;
    };
    let value = value.edited().and_then(|value| value.as_enum_mut());
    if value.is_some_and(|value| value.set_unit_variant(info.variants[picked].name)) {
        ui.report_change();
    }
}

/// The name the inspector shows for `variant`: its `name` attribute, or its
/// name in title case.
fn variant_display_name(variant: &EnumVariantInfo) -> String {
    match variant.attr("name") {
        Some(AttributeValue::String(name)) => name.to_owned(),
        _ => variant.name.from_case(Case::Pascal).to_case(Case::Title),
    }
}

/// The name the inspector shows for `instance`'s type: its `name` attribute,
/// or its short type name.
pub fn display_name(type_registry: &TypeRegistry, instance: &dyn Reflect) -> &'static str {
    type_registry
        .type_info_by_id(instance.uuid())
        .and_then(|info| {
            match info {
                TypeInfo::Struct(info) => {
                    if let Some(AttributeValue::String(str)) = info.attr("name") {
                        return Some(str);
                    }
                }
                TypeInfo::Enum(info) => {
                    if let Some(AttributeValue::String(str)) = info.attr("name") {
                        return Some(str);
                    }
                }
                _ => {}
            }
            None
        })
        .unwrap_or(instance.type_name_short())
}

/// The add-component menu category `instance`'s type names in its
/// `category` attribute, such as `"Post Processing"`, if any.
pub fn component_category(
    type_registry: &TypeRegistry,
    instance: &dyn Reflect,
) -> Option<&'static str> {
    let attr = match type_registry.type_info_by_id(instance.uuid())? {
        TypeInfo::Struct(info) => info.attr("category"),
        TypeInfo::Enum(info) => info.attr("category"),
        _ => None,
    };
    match attr {
        Some(AttributeValue::String(category)) => Some(category),
        _ => None,
    }
}

/// The name the inspector shows for the type registered as `type_uuid`, or
/// `None` when no such type is registered.
pub fn type_display_name(type_registry: &TypeRegistry, type_uuid: Uuid) -> Option<String> {
    type_registry
        .type_info_by_id(type_uuid)
        .map(|info| match info {
            TypeInfo::Struct(info) => info
                .attr("name")
                .and_then(|attr| match attr {
                    AttributeValue::String(name) => Some(name.to_string()),
                    _ => None,
                })
                .unwrap_or_else(|| short_type_name(info.type_name).to_string()),
            TypeInfo::Enum(info) => info
                .attr("name")
                .and_then(|attr| match attr {
                    AttributeValue::String(name) => Some(name.to_string()),
                    _ => None,
                })
                .unwrap_or_else(|| short_type_name(info.type_name).to_string()),
            TypeInfo::List(info) => short_type_name(info.type_name).to_string(),
            TypeInfo::Option(info) => short_type_name(info.type_name).to_string(),
            TypeInfo::Map(info) => short_type_name(info.type_name).to_string(),
            TypeInfo::None => type_uuid.to_string(),
        })
}

fn short_type_name(type_name: &str) -> &str {
    type_name.rsplit("::").next().unwrap_or(type_name)
}

fn field_display_name(field: &NamedField) -> String {
    if let Some(AttributeValue::String(name)) = field.attrs.get("name") {
        (*name).into()
    } else {
        field.name.from_case(Case::Snake).to_case(Case::Title)
    }
}

#[cfg(test)]
mod tests;
