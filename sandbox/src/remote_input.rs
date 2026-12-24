//! The host's side of its clients' tanks: it drives each from the inputs its
//! player sends, as far as those are possible.

use crate::session::ComponentRemoteTank;
use crate::tank::drive_remote_tank;
use crate::tank_input::TankInput;
use calyx_engine::net::Network;
use calyx_engine::scene::Scene;

/// How much time a player may catch up on, in seconds: inputs held up on
/// their way arrive together. A player who falls further behind loses the
/// rest.
const JITTER_ALLOWANCE: f32 = 0.25;
/// The least time an input counts for, in seconds. Every input costs the host
/// a whole step, however short, so this limits how many a player gets.
const SHORTEST_STEP: f32 = 0.0005;

/// Drives every remote player's tank by the inputs that arrived. `elapsed` is
/// the time since the last call, in seconds.
///
/// An input names no tank. It drives the one of the player it came from, so
/// nobody can drive another's.
pub(crate) fn drive_remote_players(scene: &mut Scene, network: &mut Network, elapsed: f32) {
    let received = network.receive::<TankInput>();
    let tanks: Vec<_> = scene
        .query::<ComponentRemoteTank>()
        .map(|(tank, remote)| (tank, *remote))
        .collect();
    for (tank, mut remote) in tanks {
        let player = remote.player;
        let inputs = received
            .iter()
            .filter(|(sender, _)| *sender == player)
            .filter_map(|(_, input)| input.checked());
        let inputs = remote.admit(inputs, elapsed);
        // An input it did not simulate is behind it too.
        let last = received.iter().rfind(|(sender, _)| *sender == player);
        if let Some((_, input)) = last {
            remote.last_input = input.number;
        }
        drive_remote_tank(scene, tank, &inputs);
        let _ = scene.write_component::<ComponentRemoteTank, _>(tank, |component| {
            component.time_left = remote.time_left;
            component.last_input = remote.last_input;
        });
    }
}

impl ComponentRemoteTank {
    /// Cuts `inputs` down to the time that has passed, so a player who claims
    /// more time than that is no faster for it.
    fn admit(
        &mut self,
        inputs: impl IntoIterator<Item = TankInput>,
        elapsed: f32,
    ) -> Vec<TankInput> {
        // Only what earlier frames left over is limited, so that a slow frame
        // on the host costs the players nothing.
        self.time_left = self.time_left.min(JITTER_ALLOWANCE) + elapsed;
        inputs
            .into_iter()
            .filter_map(|mut input| {
                input.duration = input.duration.min(self.time_left);
                self.time_left = (self.time_left - input.duration.max(SHORTEST_STEP)).max(0.0);
                (input.duration > 0.0).then_some(input)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
