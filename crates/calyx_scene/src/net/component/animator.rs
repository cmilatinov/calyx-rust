use crate as calyx_engine;
use crate::assets::animation_graph::AnimationParameterValue;
use crate::component::{component, AnimationParameters, ComponentUpdate};
use crate::component::{ComponentAnimator, ComponentEventContext, HookTarget};
use crate::input::Input;
use crate::net::sync::{SynchronizationOptions, Synchronized};
use crate::resource::Resources;
use crate::utils::TypeUuid;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

type Parameters = HashMap<Uuid, AnimationParameterValue>;

/// The triggers of an animator. A transition takes one back as soon as it begins, which is
/// mostly before the next network tick.
#[derive(Clone, Default)]
struct Triggers {
    /// Those that this peer set since the last tick.
    unsent: HashSet<Uuid>,
    /// How many ticks there were when `unsent` was last looked at.
    ticks: u64,
    /// Those that the owner has set and that the animator here has got.
    given: HashSet<Uuid>,
}

impl Triggers {
    /// Keeps each trigger in the `parameters` to send until a tick has sent it. There were
    /// `ticks` so far.
    fn keep(&mut self, parameters: &mut Parameters, ticks: u64) {
        if std::mem::replace(&mut self.ticks, ticks) != ticks {
            self.unsent.clear();
        }
        self.unsent.extend(set_triggers(parameters));
        for &trigger in &self.unsent {
            let trigger = parameters.entry(trigger);
            trigger.or_insert(AnimationParameterValue::Trigger);
        }
    }

    /// Takes out of the `parameters` of the owner each trigger that has set off its
    /// transition here, where the animator holds `held`. They show for a whole tick, and
    /// it would do so again.
    fn give(&mut self, parameters: &mut Parameters, held: &Parameters) {
        let set = set_triggers(parameters).collect();
        let given = std::mem::replace(&mut self.given, set);
        for trigger in given.intersection(&self.given) {
            if !held.contains_key(trigger) {
                parameters.remove(trigger);
            }
        }
    }
}

fn set_triggers(parameters: &Parameters) -> impl Iterator<Item = Uuid> + '_ {
    let set = parameters.iter().filter(|(_, value)| value.is_trigger());
    set.map(|(id, _)| *id)
}

#[component(uuid = "997d899f-b7ec-48cd-854f-0e3ec07440b6", hooks(Update))]
#[derive(Clone)]
#[reflect_attr(name = "Network Animator")]
#[serde(default)]
pub struct ComponentNetworkAnimator {
    #[serde(skip)]
    #[reflect_skip]
    parameters: Synchronized<AnimationParameters>,
    #[serde(skip)]
    #[reflect_skip]
    triggers: Triggers,
}

impl Default for ComponentNetworkAnimator {
    fn default() -> Self {
        Self {
            parameters: Synchronized::new(
                SynchronizationOptions::builder()
                    .interpolate(true)
                    .component_uuid(ComponentAnimator::type_uuid())
                    .build(),
            ),
            triggers: Triggers::default(),
        }
    }
}

impl ComponentUpdate for ComponentNetworkAnimator {
    fn update(
        this: HookTarget<Self>,
        mut ctx: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        // The synchronizer needs the whole context while it changes its own
        // state, so it runs on a copy of this component that is written back
        // after. Nothing it calls writes this component through the context,
        // so the write-back overwrites no other write.
        let Some(mut net_animator) = this.read(ctx.scene, |c| c.clone()) else {
            return;
        };
        let ticks = resources.network.sync_ticks();
        let ComponentNetworkAnimator {
            parameters,
            triggers,
        } = &mut net_animator;
        if let Some(AnimationParameters(mut value)) = parameters.update(
            &mut ctx,
            resources,
            |ComponentEventContext {
                 scene, game_object, ..
             }| {
                let Some(entry) = scene.entry(*game_object) else {
                    return Default::default();
                };
                let Ok(c_animator) = entry.get_component::<ComponentAnimator>() else {
                    return Default::default();
                };
                let mut parameters = c_animator.parameters().clone();
                triggers.keep(&mut parameters, ticks);
                AnimationParameters(parameters)
            },
        ) {
            ctx.scene
                .write_component::<ComponentAnimator, _>(ctx.game_object, |c_animator| {
                    triggers.give(&mut value, c_animator.parameters());
                    *c_animator.parameters_mut() = value;
                });
        }
        this.write(ctx.scene, |c| {
            *c = net_animator;
        });
    }
}

#[cfg(test)]
mod tests;
