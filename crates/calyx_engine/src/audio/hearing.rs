use nalgebra_glm::Vec3;

use crate::component::ComponentAudioListener;
use crate::scene::Scene;

/// How far a sound beside the listener moves to that side. At 1 the other ear
/// would hear nothing, which is unpleasant on headphones.
const MAX_PANNING: f32 = 0.8;

/// Where a sound comes from and how far it carries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Place {
    pub position: Vec3,
    pub loudest_distance: f32,
    pub silent_distance: f32,
}

/// What reaches the listener of a sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Heard {
    /// A factor of the sound's own volume.
    pub volume: f32,
    /// -1 is left and 1 is right.
    pub panning: f32,
}

impl Heard {
    /// A sound without a place.
    pub const PLAIN: Self = Self {
        volume: 1.0,
        panning: 0.0,
    };
}

/// Where a scene is heard from.
#[derive(Default)]
pub(super) struct Hearing {
    /// The last position of a listener component, which stays after its object
    /// is gone.
    listener: Option<Vec3>,
    camera: Option<Camera>,
}

#[derive(Clone, Copy)]
struct Camera {
    position: Vec3,
    right: Vec3,
}

impl Hearing {
    pub fn update(&mut self, scene: &Scene) {
        let listener = scene
            .query::<ComponentAudioListener>()
            .map(|(object, _)| object)
            .find(|object| scene.is_component_enabled::<ComponentAudioListener>(*object));
        if let Some(listener) = listener {
            self.listener = Some(scene.world_transform(listener).position);
        }
        if let Some((camera, _)) = scene.main_camera() {
            let transform = scene.world_transform(camera);
            self.camera = Some(Camera {
                position: transform.position,
                right: transform.rotation * Vec3::x(),
            });
        }
    }

    /// Without a listener and a camera, a sound is heard as if it had no place.
    pub fn hear(&self, place: Place) -> Heard {
        let Some(position) = self.listener.or(self.camera.map(|camera| camera.position)) else {
            return Heard::PLAIN;
        };
        let right = self.camera.map_or(Vec3::x(), |camera| camera.right);
        let Place {
            loudest_distance,
            silent_distance,
            ..
        } = place;
        let offset = place.position - position;
        let distance = offset.norm();
        let volume = if distance <= loudest_distance {
            1.0
        } else if distance >= silent_distance {
            0.0
        } else {
            (silent_distance - distance) / (silent_distance - loudest_distance)
        };
        // Within the loudest distance a sound moves to the middle as it comes
        // closer, so it doesn't jump from one ear to the other as it passes.
        let reach = distance.max(loudest_distance);
        let panning = if reach > 0.0 {
            offset.dot(&right) / reach * MAX_PANNING
        } else {
            0.0
        };
        Heard { volume, panning }
    }
}
