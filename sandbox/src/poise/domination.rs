//! PROTOTYPE (#610): domination. Two teams stand in capture zones to take
//! them, each zone they own scores, and the first to the target wins.

use super::nav::NavGrid;
use super::{team_of, ComponentKnockout};
use calyx_engine::component::{component, ComponentEventContext, ComponentUpdate, HookTarget};
use calyx_engine::input::Input;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, Scene};
use nalgebra_glm::Vec3;
use std::sync::Arc;

/// The two teams' numbers, as `ComponentCombatStats::team` holds them.
pub const TEAMS: [u32; 2] = [1, 2];

/// Who owns a zone and who is taking it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ZoneState {
    pub owner: Option<u32>,
    /// The team taking it, `progress` of the way there, 0 to 1.
    pub taker: Option<u32>,
    pub progress: f32,
    /// Whether both teams are in it, which stops everything.
    pub contested: bool,
}

impl ZoneState {
    /// Advances by `dt` seconds with `present` tanks of each of [`TEAMS`] in
    /// the zone, a lone tank taking it in `capture_time` seconds and each
    /// further one half as fast again. Leaving it lets the progress drain.
    /// Returns whether it changed hands.
    pub fn advance(&mut self, present: [u32; 2], dt: f32, capture_time: f32) -> bool {
        self.contested = present[0] > 0 && present[1] > 0;
        if self.contested {
            return false;
        }
        let step = dt.max(0.0) / capture_time.max(1e-3);
        let inside = (0..2).find(|&i| present[i] > 0);
        match inside.map(|i| (TEAMS[i], present[i])) {
            Some((team, count)) if self.owner != Some(team) => {
                if self.taker != Some(team) {
                    self.taker = Some(team);
                    self.progress = 0.0;
                }
                self.progress += step * (1.0 + 0.5 * (count - 1) as f32);
                if self.progress >= 1.0 {
                    *self = Self {
                        owner: Some(team),
                        ..Default::default()
                    };
                    return true;
                }
            }
            _ => {
                self.progress = (self.progress - step).max(0.0);
                if self.progress <= 0.0 {
                    self.taker = None;
                }
            }
        }
        false
    }
}

/// PROTOTYPE (#610). A round zone tanks capture by standing in it.
#[component(uuid = "6d6b0b1a-3f6f-4c93-8a52-1d6c2f0b9e34")]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Capture Zone (prototype)")]
#[serde(default)]
pub struct ComponentCaptureZone {
    /// The zone's place in the HUD's row: 0 is A.
    pub index: u32,
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub radius: f32,
    /// Seconds a lone tank takes to capture it.
    #[reflect_attr(min = 0.0, speed = 0.1)]
    pub capture_time: f32,
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) state: ZoneState,
}

impl Default for ComponentCaptureZone {
    fn default() -> Self {
        Self {
            index: 0,
            radius: 5.0,
            capture_time: 3.0,
            state: ZoneState::default(),
        }
    }
}

/// Both teams' scores and the winner.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Score {
    pub points: [f32; 2],
    pub winner: Option<u32>,
}

impl Score {
    /// The time is up: the team ahead wins, and on a tie the match goes on
    /// until one is.
    pub fn time_up(&mut self) {
        let [blue, red] = self.points;
        if self.winner.is_none() && blue != red {
            self.winner = Some(TEAMS[usize::from(red > blue)]);
        }
    }

    /// Adds `dt` seconds of the zones each team owns, at `rate` points a
    /// second each. The first past `target` wins; on a tie of both in one
    /// frame, the higher.
    pub fn advance(&mut self, owned: [u32; 2], dt: f32, rate: f32, target: f32) {
        if self.winner.is_some() {
            return;
        }
        for i in 0..2 {
            self.points[i] += owned[i] as f32 * rate * dt.max(0.0);
        }
        let ahead = usize::from(self.points[1] > self.points[0]);
        if self.points[ahead] >= target {
            self.winner = Some(TEAMS[ahead]);
            self.points = self.points.map(|points| points.min(target));
        }
    }
}

/// PROTOTYPE (#610). The domination match of the scene.
#[component(uuid = "e2c5c2a6-6f1d-4d8b-9f5f-7a0d1a3b8c46", hooks(Update))]
#[derive(Clone)]
#[reflect_attr(name = "Domination (prototype)")]
#[serde(default)]
pub struct ComponentDomination {
    /// Points that win.
    #[reflect_attr(min = 1.0, speed = 1.0)]
    pub target_score: f32,
    /// Points a second for each zone owned.
    #[reflect_attr(min = 0.0, speed = 0.05)]
    pub points_per_second: f32,
    /// Seconds a match lasts at most.
    #[reflect_attr(min = 0.0, speed = 1.0)]
    pub time_limit: f32,
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) elapsed: f32,
    #[serde(skip)]
    #[reflect_skip]
    pub(crate) score: Score,
    /// Where the bots can drive, sampled when the match starts.
    #[serde(skip)]
    #[reflect_skip]
    nav: Option<Arc<NavGrid>>,
}

impl Default for ComponentDomination {
    fn default() -> Self {
        Self {
            target_score: 120.0,
            points_per_second: 1.0,
            time_limit: 300.0,
            elapsed: 0.0,
            score: Score::default(),
            nav: None,
        }
    }
}

impl ComponentUpdate for ComponentDomination {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext { scene, .. }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        let dt = resources.time.delta_time().max(0.0);
        if winner(scene).is_some() {
            return;
        }
        if this.read(scene, |match_| match_.nav.is_none()) == Some(true) {
            let nav = NavGrid::build(scene).map(Arc::new);
            let _ = this.write(scene, |match_| match_.nav = nav);
        }
        let tanks: Vec<_> = scene
            .objects_with::<ComponentKnockout>()
            .filter(|&tank| {
                scene
                    .read_component::<ComponentKnockout, _, _>(tank, |knockout| {
                        !knockout.state().is_knocked_out()
                    })
                    .unwrap_or(false)
            })
            .map(|tank| (scene.world_transform(tank).position, team_of(scene, tank)))
            .collect();
        let mut owned = [0; 2];
        for (zone, position) in zones(scene) {
            let changed = scene
                .write_component::<ComponentCaptureZone, _>(zone, |zone| {
                    let present = TEAMS.map(|team| {
                        tanks
                            .iter()
                            .filter(|(tank, of)| {
                                *of == Some(team)
                                    && (tank - position).xz().magnitude() <= zone.radius
                                    && (tank.y - position.y).abs() < 4.0
                            })
                            .count() as u32
                    });
                    let changed = zone.state.advance(present, dt, zone.capture_time);
                    for i in 0..2 {
                        owned[i] += u32::from(zone.state.owner == Some(TEAMS[i]));
                    }
                    changed
                })
                .unwrap_or(false);
            if changed {
                for x in [-1.5, 0.0, 1.5] {
                    let at = position + Vec3::new(x, 1.0, 0.0);
                    crate::combat_vfx::spawn_impact(scene, at, true);
                }
            }
        }
        let _ = this.write(scene, |match_| {
            match_
                .score
                .advance(owned, dt, match_.points_per_second, match_.target_score);
            match_.elapsed += dt;
            if match_.elapsed >= match_.time_limit {
                match_.score.time_up();
            }
        });
    }
}

/// The capture zones and where they are, in the HUD's order.
pub(crate) fn zones(scene: &Scene) -> Vec<(GameObject, Vec3)> {
    let mut zones: Vec<_> = scene
        .objects_with::<ComponentCaptureZone>()
        .map(|zone| {
            let index = scene
                .read_component::<ComponentCaptureZone, _, _>(zone, |zone| zone.index)
                .unwrap_or(0);
            (index, zone, scene.world_transform(zone).position)
        })
        .collect();
    zones.sort_by_key(|(index, ..)| *index);
    zones.into_iter().map(|(_, zone, at)| (zone, at)).collect()
}

/// Where the bots can drive, once the scene's match has started.
pub(crate) fn nav_grid(scene: &Scene) -> Option<Arc<NavGrid>> {
    scene
        .objects_with::<ComponentDomination>()
        .find_map(|object| {
            scene
                .read_component::<ComponentDomination, _, _>(object, |match_| match_.nav.clone())
                .flatten()
        })
}

/// Has the bots look at the ground in the box from `least` to `most` again,
/// where something that stood in the way is gone, or back.
pub(crate) fn resample_ground(scene: &mut Scene, [least, most]: [Vec3; 2]) {
    let matches: Vec<_> = scene.objects_with::<ComponentDomination>().collect();
    let Some(nav) = nav_grid(scene) else {
        return;
    };
    let nav = Arc::new(nav.resampled(scene, least, most));
    for object in matches {
        let nav = nav.clone();
        let _ = scene
            .write_component::<ComponentDomination, _>(object, |match_| match_.nav = Some(nav));
    }
}

/// The team that has won the scene's match, once one has.
pub(crate) fn winner(scene: &Scene) -> Option<u32> {
    scene
        .objects_with::<ComponentDomination>()
        .find_map(|object| {
            scene
                .read_component::<ComponentDomination, _, _>(object, |match_| match_.score.winner)
                .flatten()
        })
}

/// Every zone nobody's and both scores back to 0.
pub(crate) fn reset(scene: &mut Scene) {
    for (zone, _) in zones(scene) {
        let _ = scene.write_component::<ComponentCaptureZone, _>(zone, |zone| {
            zone.state = ZoneState::default();
        });
    }
    let matches: Vec<_> = scene.objects_with::<ComponentDomination>().collect();
    for object in matches {
        let _ = scene.write_component::<ComponentDomination, _>(object, |match_| {
            match_.score = Score::default();
            match_.elapsed = 0.0;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Score, ZoneState, TEAMS};

    #[test]
    fn a_lone_team_takes_a_zone_and_a_contest_stops_it() {
        let mut zone = ZoneState::default();
        assert!(!zone.advance([1, 0], 1.0, 3.0));
        assert_eq!(zone.taker, Some(TEAMS[0]));
        let before = zone;
        assert!(!zone.advance([1, 1], 5.0, 3.0));
        assert!(zone.contested);
        assert_eq!(zone.progress, before.progress);
        assert!(zone.advance([1, 0], 2.1, 3.0));
        assert_eq!((zone.owner, zone.progress), (Some(TEAMS[0]), 0.0));
        // The other team starts from nothing, and two are faster than one.
        assert!(!zone.advance([0, 2], 1.0, 3.0));
        assert!((zone.progress - 0.5).abs() < 1e-5);
        // Left alone, the progress drains and the owner keeps it.
        assert!(!zone.advance([0, 0], 9.0, 3.0));
        assert_eq!((zone.owner, zone.taker), (Some(TEAMS[0]), None));
    }

    #[test]
    fn owned_zones_score_until_a_team_wins() {
        let mut score = Score::default();
        score.advance([2, 1], 10.0, 1.0, 60.0);
        assert_eq!((score.points, score.winner), ([20.0, 10.0], None));
        score.advance([1, 3], 20.0, 1.0, 60.0);
        assert_eq!((score.points, score.winner), ([40.0, 60.0], Some(TEAMS[1])));
        // Nothing scores after a win.
        score.advance([3, 0], 100.0, 1.0, 60.0);
        assert_eq!(score.points, [40.0, 60.0]);
    }
}
