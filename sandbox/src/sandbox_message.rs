//! The kills the host of a session sends its clients. The host alone decides
//! who was killed, and a client shows what it is told.

use crate::combat::{record_kill, show_kill, Combatant, KillEvent};
use crate::session::{follows_host, player_tanks};
use calyx_engine::net::{NetMessage, Network, Relay};
use calyx_engine::scene::{GameObject, Scene};
use calyx_engine::utils::TypeUuid;
use serde::{Deserialize, Serialize};

/// Something that happened on the host. Unlike a
/// [`MatchSnapshot`](crate::match_snapshot::MatchSnapshot) it is sent once, so
/// it travels reliably.
#[derive(Clone, Debug, Serialize, Deserialize, TypeUuid)]
#[uuid = "52d8f0b6-93c7-4e1a-b4f5-1d6a7c08e2f3"]
pub(crate) enum SandboxMessage {
    Kill {
        killer: Option<NetCombatant>,
        victim: NetCombatant,
    },
}

impl NetMessage for SandboxMessage {
    fn relay(&self) -> Relay {
        match self {
            Self::Kill { .. } => Relay::ToAll,
        }
    }
}

/// A [`Combatant`] as it travels. Every peer plays its own scene's tank, so
/// that object is another player's tank on each peer. A player is therefore
/// named by their network id.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum NetCombatant {
    Player(u64),
    /// A sentry or practice target, which has the same id on every peer.
    Object(Combatant),
}

impl NetCombatant {
    fn new(scene: &Scene, players: &[(u64, GameObject)], object: GameObject) -> Self {
        players
            .iter()
            .find(|(_, tank)| *tank == object)
            .map_or_else(
                || Self::Object(Combatant::of(scene, object)),
                |(player, _)| Self::Player(*player),
            )
    }

    /// The combatant in this peer's scene. `None` for a player with no tank
    /// here.
    fn resolve(self, scene: &Scene, players: &[(u64, GameObject)]) -> Option<Combatant> {
        match self {
            Self::Player(player) => players
                .iter()
                .find(|(other, _)| *other == player)
                .map(|(_, tank)| Combatant::of(scene, *tank)),
            Self::Object(combatant) => Some(combatant),
        }
    }
}

/// Records that `killer` destroyed `victim`, and tells the clients when
/// hosting. On a client only the host's kills count, so this does nothing.
pub(crate) fn report_kill(
    scene: &mut Scene,
    network: &mut Network,
    killer: Option<GameObject>,
    victim: GameObject,
) {
    if follows_host(scene) {
        return;
    }
    if network.is_host() {
        let players = player_tanks(scene, network.local_id());
        let combatant = |object| NetCombatant::new(scene, &players, object);
        network.send(SandboxMessage::Kill {
            killer: killer.map(combatant),
            victim: combatant(victim),
        });
    }
    let event = KillEvent::new(scene, killer, victim);
    record_kill(scene, &event);
}

/// The messages of type `M` that came from the host. The server relays what a
/// client sends as the owner of a network object, so another player can send
/// this peer any message. Those are refused.
pub(crate) fn receive_from_host<M: NetMessage>(network: &mut Network) -> Vec<M> {
    let messages = network.receive::<M>().into_iter();
    messages
        .filter_map(|(sender, message)| {
            if Some(sender) != network.host_id() {
                log::warn!("Refused a message from player {sender}, who is not the host");
                return None;
            }
            Some(message)
        })
        .collect()
}

/// Shows the kills the host sent.
pub(crate) fn receive_messages(scene: &mut Scene, network: &mut Network) {
    for message in receive_from_host::<SandboxMessage>(network) {
        match message {
            SandboxMessage::Kill { killer, victim } => {
                let players = player_tanks(scene, network.local_id());
                let Some(victim) = victim.resolve(scene, &players) else {
                    log::warn!("Ignored a kill of a player who has no tank here");
                    continue;
                };
                let killer = killer.and_then(|killer| killer.resolve(scene, &players));
                show_kill(scene, &KillEvent { killer, victim });
            }
        }
    }
}
