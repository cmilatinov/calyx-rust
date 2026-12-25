use crate::audio::AudioManager;
use crate::core::Time;
pub use crate::core::{Resource, ResourceMap};
use crate::input::InputState;
use crate::net::Network;
use crate::physics::PhysicsConfiguration;
use crate::runtime::HostCommands;
use crate::steam::Steam;
pub use calyx_engine_derive::Resource;

/// The runtime resources a game loop updates the scene with: the engine's
/// built-ins as fields, and the resources a project or host adds in
/// `extensions`.
#[derive(Default)]
pub struct Resources {
    /// Frame time and fixed-tick conversion.
    pub time: Time,
    /// Plays sounds.
    pub audio: AudioManager,
    /// The active client, the optional host server and replication state.
    pub network: Network,
    /// Gravity and the other physics settings.
    pub physics_configuration: PhysicsConfiguration,
    /// The action map and the input state carried across frames.
    pub input: InputState,
    /// The commands game code issued for its host this frame: see
    /// [`HostCommand`](crate::runtime::HostCommand).
    pub host_commands: HostCommands,
    /// The connection to Steam, which only the standalone player starts.
    pub steam: Steam,
    /// Resources added by project code or the host, by type.
    pub extensions: ResourceMap,
}
