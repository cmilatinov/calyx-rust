use calyx_engine::component::GroupMask;
use calyx_engine::reflect::{Reflect, ReflectDefault};
use calyx_engine::ui::ListOption;
use calyx_engine::utils::TypeUuid;
use uuid::Uuid;

use crate::reflect_ui::inspector_ui::{InspectorUi, Picker};
use crate::reflect_ui::slot::Slot;
use crate::reflect_ui::type_inspector::{InspectorContext, ReflectTypeInspector, TypeInspector};

/// Edits a mask of collision groups as a list of the groups.
#[derive(Default, Clone, TypeUuid, Reflect)]
#[uuid = "e3a95b12-0c7d-4d68-9f41-7b2e6c8d5a03"]
#[reflect(Default, TypeInspector)]
pub struct GroupMaskInspector;

/// How many collision groups a mask holds.
const GROUP_COUNT: u32 = u32::BITS;
/// The ids of the options that turn every group on or off.
const ALL: &str = "all";
const NONE: &str = "none";

/// A short summary of a group mask: `All`, `None`, or its groups numbered
/// from 1.
fn group_mask_text(mask: u32) -> String {
    match mask {
        u32::MAX => "All".to_owned(),
        0 => "None".to_owned(),
        _ => (0..GROUP_COUNT)
            .filter(|bit| mask & (1 << bit) != 0)
            .map(|bit| (bit + 1).to_string())
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// A list of the collision groups, of which the user chooses any number.
pub(super) fn group_mask(ui: &mut InspectorUi, mask: &mut u32) {
    let groups = 0..GROUP_COUNT;
    let on = groups.clone().filter(|bit| *mask & (1 << bit) != 0);
    let picker = Picker {
        label: group_mask_text(*mask),
        chosen: on.map(|bit| bit.to_string()).collect(),
        multiple: true,
        ..Default::default()
    };
    let picked = ui.pick(picker, |_| {
        let every = [ListOption::new(ALL, "All"), ListOption::new(NONE, "None")];
        let groups =
            groups.map(|bit| ListOption::new(bit.to_string(), format!("Group {}", bit + 1)));
        every.into_iter().chain(groups).collect()
    });
    let Some(picked) = picked else {
        return;
    };
    let changed = match (picked.as_str(), picked.parse::<u32>()) {
        (ALL, _) => u32::MAX,
        (NONE, _) => 0,
        (_, Ok(bit)) => *mask ^ (1 << bit),
        _ => *mask,
    };
    if changed != *mask {
        *mask = changed;
        ui.report_change();
    }
}

impl TypeInspector for GroupMaskInspector {
    fn target_type_uuids(&self) -> Vec<Uuid> {
        vec![GroupMask::type_uuid()]
    }

    fn show(&self, ui: &mut InspectorUi, _ctx: &InspectorContext, value: &mut Slot) {
        value.with(|mask: &mut GroupMask| group_mask(ui, &mut mask.0));
    }
}

#[cfg(test)]
mod tests;
