//! Multiplayer and replication APIs.
//!
//! The net module exposes the high-level client, server, message, and network
//! ownership types used to drive the engine's Renet-based multiplayer layer.

mod client;
mod component;
mod ending;
mod game_message;
mod ids;
mod link;
mod message;
mod network;
mod object_index;
mod outgoing_syncs;
mod playback;
mod replication;
mod server;
mod snapshot;
#[cfg(any(feature = "steam", test))]
mod steam;
mod sync;

pub use client::*;
pub use component::*;
pub use ending::Departure;
pub use game_message::{NetEvent, NetMessage, Relay, RelayTarget};
pub use ids::*;
pub use link::{LinkState, LinkTrouble};
pub use message::*;
pub use network::*;
pub use server::*;
pub use snapshot::*;

#[cfg(test)]
mod tests;
