// wgpu's nested handle types exceed the default trait-solver depth when
// checking Send/Sync on assets and components that hold GPU resources.
#![recursion_limit = "256"]

pub mod arena;
pub mod brush;
pub mod collision;
pub mod combat;
mod combat_events;
pub mod combat_sounds;
pub mod combat_vfx;
pub mod drive_surface;
pub mod game_state;
pub mod health;
pub mod hud;
pub mod hull;
pub mod map_palette;
pub mod match_rules;
mod match_snapshot;
pub mod match_sounds;
mod player_volumes;
/// PROTOTYPE (#610): a knockout meter, knockdowns, knockouts and abilities.
pub mod poise;
mod prediction;
pub mod projectile;
pub mod remote_input;
pub mod restart;
mod sandbox_message;
pub mod sentry;
pub mod session;
pub mod spawn;
pub mod tank;
pub mod tank_camera;
pub mod tank_input;
pub mod track_marks;
pub mod turret;
pub mod vision;

use calyx_engine::reflect::type_registry::TypeRegistry;
use calyx_engine::render::postprocess::PostProcessPassRegistration;
use vision::fog_of_war::pass::FogOfWarPass;

#[no_mangle]
pub extern "C" fn plugin_main(registry: &mut TypeRegistry) {
    registry.register_crate(env!("CARGO_PKG_NAME"));
    // Fog of war darkens the inked image by what the side sees of each
    // surface, before FXAA smooths its hard edges.
    registry.register_post_process_pass(|context| Ok(Box::new(FogOfWarPass::new(context)?)));
}

#[cfg(test)]
#[path = "../tests/match_scene/mod.rs"]
mod match_scene;
#[cfg(test)]
mod tests;
