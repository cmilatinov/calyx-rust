//! PROTOTYPE (#610): the three abilities a tank carries, besides its dash.

use super::gadgets::Gadget;
use calyx_engine::reflect::Reflect;
use calyx_engine::utils::TypeUuid;
use serde::{Deserialize, Serialize};

/// The input actions that use each slot's ability.
pub const SLOT_ACTIONS: [&str; 3] = ["ability_1", "ability_2", "ability_3"];
/// The input actions that put the next ability in each slot.
pub const CHANGE_ACTIONS: [&str; 3] = ["change_ability_1", "change_ability_2", "change_ability_3"];

/// An ability a slot can hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, TypeUuid, Serialize, Deserialize, Reflect)]
#[uuid = "2c8d1f7a-64f1-4f0e-8d5c-0b7a5e93c1d4"]
pub enum Ability {
    #[default]
    Hook,
    Boot,
    Block,
    Mine,
    Well,
    Swap,
    Pad,
    Slam,
    Wall,
    Tether,
    Sticky,
}

impl Ability {
    pub const ALL: [Self; 11] = [
        Self::Hook,
        Self::Boot,
        Self::Block,
        Self::Mine,
        Self::Well,
        Self::Swap,
        Self::Pad,
        Self::Slam,
        Self::Wall,
        Self::Tether,
        Self::Sticky,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Hook => "Hook",
            Self::Boot => "Boot",
            Self::Block => "Block",
            Self::Mine => "Mine",
            Self::Well => "Well",
            Self::Swap => "Swap",
            Self::Pad => "Pad",
            Self::Slam => "Slam",
            Self::Wall => "Wall",
            Self::Tether => "Tether",
            Self::Sticky => "Sticky",
        }
    }

    /// The gadget it uses, for the abilities that are one.
    pub(crate) fn gadget(self) -> Option<Gadget> {
        Some(match self {
            Self::Swap => Gadget::Swap,
            Self::Pad => Gadget::Pad,
            Self::Slam => Gadget::Slam,
            Self::Wall => Gadget::Wall,
            Self::Tether => Gadget::Tether,
            Self::Sticky => Gadget::Sticky,
            Self::Hook | Self::Boot | Self::Block | Self::Mine | Self::Well => return None,
        })
    }

    /// Whether it also works while the tank tumbles.
    pub(crate) fn works_tumbling(self) -> bool {
        matches!(self, Self::Swap | Self::Slam)
    }
}

/// `slots` with the next ability no slot holds in the slot at `index`.
pub(crate) fn change(mut slots: [Ability; 3], index: usize) -> [Ability; 3] {
    let start = Ability::ALL
        .iter()
        .position(|&ability| ability == slots[index])
        .unwrap_or(0);
    let mut after = Ability::ALL.iter().cycle().skip(start + 1);
    if let Some(&next) = after.find(|ability| !slots.contains(ability)) {
        slots[index] = next;
    }
    slots
}

#[cfg(test)]
mod tests {
    use super::{change, Ability};

    #[test]
    fn changing_a_slot_goes_round_every_ability_no_other_slot_holds() {
        let mut slots = [Ability::Hook, Ability::Boot, Ability::Block];
        slots = change(slots, 0);
        assert_eq!(slots[0], Ability::Mine);
        for _ in 0..8 {
            slots = change(slots, 0);
        }
        assert_eq!(slots, [Ability::Hook, Ability::Boot, Ability::Block]);
    }
}
