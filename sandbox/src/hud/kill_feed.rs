//! Confirmed kills: team colours for tanks, neutral attribution for hazards.
use super::paint::{BLUE, GREY, RED};
use super::pieces::FeedLine;
use crate::combat::{combat_team, ComponentKillFeed};
use crate::match_rules::{match_mode, MatchMode};
use calyx_engine::scene::{GameObject, Scene};
use calyx_engine::utils::Uuid;

/// The newest kills `player`'s HUD shows.
pub(super) fn lines(scene: &Scene, player: GameObject) -> Vec<FeedLine> {
    let team = combat_team(scene, player);
    let player_id = scene.uuid(player);
    let teams_count = match_mode(scene) == MatchMode::TeamDeathmatch;
    // In free for all only the player's own name is on its side.
    let color = |other: Option<u32>, id: Option<Uuid>| match other {
        None => GREY,
        _ if id == Some(player_id) => BLUE,
        Some(t) if teams_count && Some(t) == team => BLUE,
        _ => RED,
    };
    let name = |id: Option<Uuid>, name: &str| {
        if id == Some(player_id) {
            "You".to_string()
        } else {
            name.to_string()
        }
    };
    scene
        .read_component::<ComponentKillFeed, _, _>(player, |feed| {
            feed.entries()
                .take(3)
                .map(|entry| FeedLine {
                    by: entry.killer.as_deref().map(|killer| {
                        (
                            name(entry.killer_id, killer),
                            color(entry.killer_team, entry.killer_id),
                        )
                    }),
                    icon: "rifle",
                    victim: (
                        name(Some(entry.victim_id), &entry.victim),
                        color(entry.victim_team, Some(entry.victim_id)),
                    ),
                    opacity: feed.opacity(entry),
                })
                .collect()
        })
        .unwrap_or_default()
}
