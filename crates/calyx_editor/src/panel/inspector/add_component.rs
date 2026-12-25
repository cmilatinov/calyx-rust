use std::collections::HashSet;

use calyx_engine::registries::Registries;
use calyx_engine::ui::ListOption;
use uuid::Uuid;

use crate::reflect_ui::component_inspector::{component_category, display_name};
use crate::reflect_ui::inspector_ui::InspectorUi;

/// A field that opens a list of the registered components an object does not have yet.
/// `present` gives those it has, and runs only while the field is built. Returns the type
/// of the component the user picked.
pub(super) fn field(
    ui: &mut InspectorUi,
    registries: &Registries,
    present: impl FnOnce() -> HashSet<Uuid>,
) -> Option<Uuid> {
    let entries = match ui.frame() {
        Some(_) => Vec::new(),
        None => {
            let present = present();
            let types = registries.types();
            let components = registries.components();
            let missing = components
                .components()
                .filter(|(type_uuid, _)| !present.contains(type_uuid));
            missing
                .map(|(type_uuid, component)| MenuEntry {
                    type_uuid: *type_uuid,
                    name: display_name(&types, component.as_reflect()),
                    category: component_category(&types, component.as_reflect()),
                })
                .collect()
        }
    };
    ui.add_field("Add component", in_menu_order(entries).iter().map(option))
}

/// A component the add-component menu can offer.
#[derive(Clone, Copy, Debug, PartialEq)]
struct MenuEntry {
    type_uuid: Uuid,
    name: &'static str,
    category: Option<&'static str>,
}

/// `entries` with those without a category first, then one group per
/// category in name order, each sorted by name.
fn in_menu_order(mut entries: Vec<MenuEntry>) -> Vec<MenuEntry> {
    entries.sort_by_key(|entry| (entry.category, entry.name));
    entries
}

fn option(entry: &MenuEntry) -> ListOption {
    let option = ListOption::new(entry.type_uuid.to_string(), entry.name);
    match entry.category {
        Some(category) => option.group(category),
        None => option,
    }
}

#[cfg(test)]
mod tests;
