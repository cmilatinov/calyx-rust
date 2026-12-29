use crate as calyx_engine;
use crate::component::{
    component, ComponentEventContext, ComponentTransform, ComponentUpdate, HookTarget,
};
use crate::input::Input;
use crate::math::Transform;
use crate::net::sync::{SynchronizationOptions, Synchronized};

use crate::resource::Resources;
use crate::utils::TypeUuid;

#[component(uuid = "9eb02caf-dcf2-4ea4-98bf-5c170230b9a2", hooks(Update))]
#[derive(Clone)]
#[reflect_attr(name = "Network Transform")]
#[serde(default)]
pub struct ComponentNetworkTransform {
    #[reflect_skip]
    #[serde(skip)]
    transform: Synchronized<Transform>,
    /// Where the others hear that it is, if it belongs to this peer.
    #[reflect_skip]
    #[serde(skip)]
    told: Option<Transform>,
}

impl Default for ComponentNetworkTransform {
    fn default() -> Self {
        Self {
            transform: Synchronized::new(
                SynchronizationOptions::builder()
                    .interpolate(true)
                    .component_uuid(ComponentTransform::type_uuid())
                    .build(),
            ),
            told: None,
        }
    }
}

/// How far something moves, in metres, before that is sent, and how much of its scale or
/// of a part of its rotation changes.
const MOVES: f32 = 0.0005;
const TURNS: f32 = 0.0001;

/// Whether `a` and `b` are the same to everybody who sees them. Physics changes the last
/// digits of what it holds in place all the time, and only what changes is sent.
fn looks_like(a: &Transform, b: &Transform) -> bool {
    let (turned, there) = (a.rotation.coords, b.rotation.coords);
    let turns = (turned - there).norm().min((turned + there).norm());
    (a.position - b.position).norm() < MOVES && (a.scale - b.scale).norm() < MOVES && turns < TURNS
}

impl ComponentNetworkTransform {
    /// Forgets where the owner said the object is, and shows it where it is said to
    /// be next.
    pub fn start_anew(&mut self) {
        self.transform.start_anew();
    }

    /// How often the owner's places were timed anew, as they suddenly took another
    /// time to get here.
    pub fn restarts(&self) -> u32 {
        self.transform.restarts()
    }
}

impl ComponentUpdate for ComponentNetworkTransform {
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
        let Some(mut net_transform) = this.read(ctx.scene, |c| c.clone()) else {
            return;
        };
        let told = &mut net_transform.told;
        if let Some(value) = net_transform.transform.update(
            &mut ctx,
            resources,
            |ComponentEventContext {
                 scene, game_object, ..
             }| {
                let Some(entry) = scene.entry(*game_object) else {
                    return Default::default();
                };
                let Some(c_transform) = entry.get_component::<ComponentTransform>().ok() else {
                    return Default::default();
                };
                let there = c_transform.transform;
                let stays = told.filter(|told| looks_like(told, &there));
                *told.insert(stays.unwrap_or(there))
            },
        ) {
            ctx.scene
                .write_component::<ComponentTransform, _>(ctx.game_object, |c_transform| {
                    c_transform.transform = value;
                });
        }
        this.write(ctx.scene, |c| {
            *c = net_transform;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nalgebra::UnitQuaternion;
    use nalgebra_glm::Vec3;

    #[test]
    fn what_physics_holds_in_place_stays_where_it_is() {
        let at = |along: f32, turned: f32| {
            let place = Vec3::new(12.3 + along, -0.0542, 97.6);
            let turned = UnitQuaternion::from_euler_angles(0.3, 1.2 + turned, -0.7);
            Transform::from_components(place, turned, Vec3::repeat(1.0))
        };
        assert!(looks_like(&at(0.0, 0.0), &at(0.000_01, 0.000_01)));
        assert!(!looks_like(&at(0.0, 0.0), &at(0.002, 0.0)));
        assert!(!looks_like(&at(0.0, 0.0), &at(0.0, 0.002)));
    }
}
