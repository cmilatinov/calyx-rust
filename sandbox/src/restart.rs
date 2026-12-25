//! Starting the match over from the first moment, with the targets and
//! sentries it began with.

use calyx_engine::component::{component, ComponentEventContext, ComponentUpdate, HookTarget};
use calyx_engine::input::Input;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{Prefab, Scene};
use calyx_engine::utils::Uuid;
use std::sync::Arc;

use crate::game_state::{reset_combat, ComponentGameState, GamePhase};
use crate::health::ComponentHealth;

/// Restarts the scene's match on the `restart_match` action.
///
/// Only for a player who is alone: what comes back has another id than before,
/// so the clients of a session would not know it.
#[component(uuid = "0b9e6f14-52c7-4d38-a1f3-c46d8e7b2095", hooks(Update))]
#[derive(Clone, Default)]
#[reflect_attr(name = "Match Restart")]
#[serde(default)]
pub struct ComponentMatchRestart {
    /// What can be destroyed for good, as it was at the first update.
    #[serde(skip)]
    #[reflect_skip]
    targets: Option<Vec<Target>>,
}

#[derive(Clone)]
struct Target {
    /// Its id, or that of the last copy of it.
    id: Uuid,
    parent: Option<Uuid>,
    copy: Arc<Prefab>,
}

impl Target {
    fn all(scene: &Scene) -> Vec<Self> {
        scene
            .query::<ComponentHealth>()
            .filter(|(_, health)| health.destroy_on_death)
            .map(|(object, _)| Self {
                id: scene.uuid(object),
                parent: scene
                    .ancestors(object)
                    .find(|&ancestor| ancestor != object && ancestor != scene.root())
                    .map(|parent| scene.uuid(parent)),
                copy: Arc::new(scene.create_prefab(object)),
            })
            .collect()
    }

    /// Replaces the target, whatever is left of it, by a copy.
    fn restore(&mut self, scene: &mut Scene) {
        let parent = self.parent.and_then(|parent| scene.find(parent));
        match scene.instantiate_prefab(&self.copy, parent) {
            Ok(copy) => {
                if let Some(old) = scene.find(self.id) {
                    scene.delete(old);
                }
                self.id = scene.uuid(copy);
            }
            Err(error) => log::error!("A target did not come back: {error}"),
        }
    }
}

impl ComponentUpdate for ComponentMatchRestart {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext { scene, .. }: ComponentEventContext,
        resources: &mut Resources,
        input: &Input,
    ) {
        let Some(Self { targets }) = this.read(scene, Clone::clone) else {
            return;
        };
        let Some(mut targets) = targets else {
            let targets = Target::all(scene);
            let _ = this.write(scene, |restart| restart.targets = Some(targets));
            return;
        };
        let Some((state, phase)) = scene
            .query::<ComponentGameState>()
            .next()
            .map(|(object, state)| (object, state.current_phase()))
        else {
            return;
        };
        let alone = resources.network.local_id().is_none();
        if !alone
            || !matches!(phase, GamePhase::Playing | GamePhase::GameOver)
            || !input.action("restart_match").just_pressed()
        {
            return;
        }
        for target in &mut targets {
            target.restore(scene);
        }
        reset_combat(scene);
        crate::match_rules::start_over(scene);
        // Through the lobby, but within this frame, so no screen shows.
        let _ = scene.write_component::<ComponentGameState, _>(state, |state| {
            state.transition_to(GamePhase::Lobby);
            state.transition_to(GamePhase::Playing);
        });
        // Nothing else sees that another match began.
        crate::combat_sounds::start_over(scene, &mut resources.audio);
        crate::match_sounds::play_start(scene, resources);
        let _ = this.write(scene, |restart| restart.targets = Some(targets));
    }
}

#[cfg(test)]
mod tests;
