use crate::health::ComponentHealth;
use crate::hull::TANK_COLLIDER_HALF_EXTENTS;
use calyx_engine::component::{component, ComponentEventContext, ComponentUpdate, HookTarget};
use calyx_engine::input::Input;
use calyx_engine::math::Transform;
use calyx_engine::resource::Resources;
use calyx_engine::scene::{GameObject, Scene};
use calyx_engine::utils::Uuid;

pub const SPAWN_TEAM_ANY: u32 = u32::MAX;

#[component(uuid = "876c7327-0d92-4242-b567-fd9a258c6c06")]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Spawn Point")]
#[serde(default)]
pub struct ComponentSpawnPoint {
    pub team: u32,
    pub order: u32,
    pub radius: f32,
    pub active: bool,
}

impl Default for ComponentSpawnPoint {
    fn default() -> Self {
        Self {
            team: SPAWN_TEAM_ANY,
            order: 0,
            radius: 1.0,
            active: true,
        }
    }
}

#[component(uuid = "28ca6ba9-20bd-4077-8f35-1cf8483c6f4e", hooks(Update))]
#[derive(Clone, Copy)]
#[reflect_attr(name = "Respawn State")]
#[serde(default)]
pub struct ComponentRespawnState {
    pub team: u32,
    pub respawn_delay: f32,
    pub respawn_remaining: f32,
    pub invulnerability_duration: f32,
    pub invulnerability_remaining: f32,
    pub alive: bool,
    pub death_requested: bool,
    pub respawn_requested: bool,
}

impl Default for ComponentRespawnState {
    fn default() -> Self {
        Self {
            team: SPAWN_TEAM_ANY,
            respawn_delay: 3.0,
            respawn_remaining: 0.0,
            invulnerability_duration: 2.0,
            invulnerability_remaining: 0.0,
            alive: true,
            death_requested: false,
            respawn_requested: false,
        }
    }
}

impl ComponentRespawnState {
    pub fn is_invulnerable(&self) -> bool {
        self.alive && self.invulnerability_remaining > f32::EPSILON
    }

    /// Returns whether gameplay should be disabled during death, respawn, or
    /// post-spawn invulnerability.
    pub fn is_gameplay_locked(&self) -> bool {
        !self.alive || self.death_requested || self.is_invulnerable()
    }

    pub fn request_death(&mut self) {
        self.death_requested = true;
    }

    pub fn request_respawn(&mut self) {
        self.respawn_requested = true;
    }

    fn tick(&mut self, dt: f32) -> Option<RespawnAction> {
        let dt = dt.max(0.0);

        if self.death_requested {
            self.death_requested = false;
            if self.alive {
                self.alive = false;
                self.respawn_requested = false;
                self.respawn_remaining = self.respawn_delay.max(0.0);
                self.invulnerability_remaining = 0.0;
            }
            return None;
        }

        if self.alive {
            self.respawn_requested = false;
            self.invulnerability_remaining = (self.invulnerability_remaining - dt).max(0.0);
            return None;
        }

        self.respawn_remaining = (self.respawn_remaining - dt).max(0.0);
        if self.respawn_remaining <= f32::EPSILON {
            self.respawn_requested = true;
        }

        self.respawn_requested.then_some(RespawnAction::Spawn)
    }

    fn mark_spawned(&mut self) {
        self.alive = true;
        self.death_requested = false;
        self.respawn_requested = false;
        self.respawn_remaining = 0.0;
        self.invulnerability_remaining = self.invulnerability_duration.max(0.0);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RespawnAction {
    Spawn,
}

impl ComponentUpdate for ComponentRespawnState {
    fn update(
        this: HookTarget<Self>,
        ComponentEventContext { scene, .. }: ComponentEventContext,
        resources: &mut Resources,
        _input: &Input,
    ) {
        update_respawn_state(scene, this.game_object(), resources.time.delta_time());
    }
}

pub fn update_respawn_state(scene: &mut Scene, game_object: GameObject, dt: f32) -> bool {
    // A tank destroyed as the match ended stays down on the final scoreboard,
    // and nobody comes back outside play.
    // A client's tanks come back when the host's do.
    if crate::game_state::combat_paused(scene) || crate::session::follows_host(scene) {
        return false;
    }
    let Some(mut state) =
        scene.read_component::<ComponentRespawnState, _, _>(game_object, |component| *component)
    else {
        return false;
    };

    let should_spawn = state.tick(dt) == Some(RespawnAction::Spawn);
    let spawned = should_spawn && place_at_spawn(scene, game_object, state.team);
    if spawned {
        state.mark_spawned();
    }

    if spawned {
        let _ = scene.write_component::<ComponentHealth, _>(game_object, |health| {
            health.restore_full();
        });
    }

    let _ = scene.write_component::<ComponentRespawnState, _>(game_object, |component| {
        *component = state;
    });
    spawned
}

/// Moves `game_object`, with the rig it belongs to, onto `team`'s first
/// spawn point no other tank stands on, or its first when all are taken, facing the way the point faces.
/// Returns `false`, leaving it where it is, when the scene has no spawn point for `team`.
fn place_at_spawn(scene: &mut Scene, game_object: GameObject, team: u32) -> bool {
    let point = free_spawn_point(scene, team, Some(game_object), &[])
        .map(|point| scene.world_transform(point));
    let Some(transform) = point.or_else(|| find_spawn_transform(scene, team)) else {
        return false;
    };
    place_at(scene, game_object, &transform);
    true
}

/// Moves `game_object`, with the rig it belongs to, to `transform`'s position
/// and turns it to face the same way.
pub(crate) fn place_at(scene: &mut Scene, game_object: GameObject, transform: &Transform) {
    let respawn_target = respawn_transform_target(scene, game_object);
    let mut target_transform = scene.world_transform(respawn_target);
    target_transform.position += transform.position - scene.world_transform(game_object).position;
    scene.set_world_transform(respawn_target, target_transform.matrix());
    let mut controlled_transform = scene.world_transform(game_object);
    controlled_transform.rotation = transform.rotation;
    scene.set_world_transform(game_object, controlled_transform.matrix());
}

/// Starts `game_object` afresh for a new match: alive at its spawn point, with
/// no respawn pending and no spawn protection, so it can move as soon as the
/// match starts. Its health is restored separately.
pub(crate) fn reset_for_match(scene: &mut Scene, game_object: GameObject) {
    let Some(team) =
        scene.read_component::<ComponentRespawnState, _, _>(game_object, |state| state.team)
    else {
        return;
    };
    place_at_spawn(scene, game_object, team);
    stand_ready(scene, game_object);
}

/// Puts `tank` on `team`, ready to play at the spawn point with the id
/// `spawn`.
pub(crate) fn join_team(scene: &mut Scene, tank: GameObject, team: u32, spawn: Uuid) {
    if let Some(point) = scene.find(spawn) {
        let transform = scene.world_transform(point);
        place_at(scene, tank, &transform);
    }
    let _ = scene.write_component::<ComponentRespawnState, _>(tank, |state| state.team = team);
    stand_ready(scene, tank);
}

fn stand_ready(scene: &mut Scene, tank: GameObject) {
    let _ = scene.write_component::<ComponentRespawnState, _>(tank, |state| {
        state.alive = true;
        state.death_requested = false;
        state.respawn_requested = false;
        state.respawn_remaining = 0.0;
        state.invulnerability_remaining = 0.0;
    });
}

fn respawn_transform_target(scene: &Scene, game_object: GameObject) -> GameObject {
    scene
        .ancestors(game_object)
        .find(|parent| *parent != scene.root())
        .unwrap_or(game_object)
}

/// The spawn point `team` uses first.
pub fn find_spawn_transform(scene: &Scene, team: u32) -> Option<Transform> {
    spawn_points(scene, team)
        .first()
        .map(|(point, _)| scene.world_transform(*point))
}

/// The first of `team`'s spawn points that is not in `taken` and that no live
/// tank but `tank` stands on.
pub(crate) fn free_spawn_point(
    scene: &Scene,
    team: u32,
    tank: Option<GameObject>,
    taken: &[Uuid],
) -> Option<GameObject> {
    let tanks: Vec<_> = crate::vision::tank_combatants(scene)
        .filter(|&other| Some(other) != tank && crate::vision::is_live_tank(scene, other))
        .map(|other| scene.world_transform(other).position)
        .collect();
    spawn_points(scene, team)
        .into_iter()
        .filter(|(point, _)| !taken.contains(&scene.uuid(*point)))
        .find(|(point, spawn)| {
            let at = scene.world_transform(*point).position;
            let clearance = spawn.radius + TANK_COLLIDER_HALF_EXTENTS.z;
            tanks
                .iter()
                .all(|other| (other.x - at.x).hypot(other.z - at.z) >= clearance)
        })
        .map(|(point, _)| point)
}

/// `team`'s active spawn points in the order it uses them: its own before
/// those open to every team, each by `order`.
fn spawn_points(scene: &Scene, team: u32) -> Vec<(GameObject, ComponentSpawnPoint)> {
    let mut points: Vec<_> = scene
        .objects_with::<ComponentSpawnPoint>()
        .filter_map(|point| {
            scene
                .read_component::<ComponentSpawnPoint, _, _>(point, |spawn| *spawn)
                .filter(|spawn| spawn.active)
                .filter(|spawn| spawn.team == team || spawn.team == SPAWN_TEAM_ANY)
                .map(|spawn| (point, spawn))
        })
        .collect();
    points.sort_by_key(|(_, spawn)| (spawn.team != team, spawn.order));
    points
}

#[cfg(test)]
mod tests;
