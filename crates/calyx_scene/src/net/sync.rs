use crate::component::ComponentEventContext;
use crate::core::Time;
use crate::net::playback::Playback;
use crate::net::{
    ComponentNetworkObject, GameMessage, MessageHandler, MessageHandlerResult, MessageRoute,
    MessageSender,
};
use crate::resource::Resources;
use lerp::Lerp;
use renet::ClientId;
use serde::de::DeserializeOwned;
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

/// How many network ticks behind its owner's latest syncs a value is shown. The
/// syncs of one tick arrive together, up to a tick after the last ones were read,
/// so this leaves one more for those that take longer.
const TICKS_BEHIND: f64 = 3.0;

#[derive(Clone, TypedBuilder)]
pub struct SynchronizationOptions {
    #[builder(default = true)]
    pub interpolate: bool,
    pub component_uuid: Uuid,
}

#[derive(Clone)]
pub struct Synchronized<T> {
    options: SynchronizationOptions,
    /// The peer that owned the object in the last update.
    owner: Option<ClientId>,
    /// What that peer sent.
    playback: Playback<T>,
}

impl<T: Serialize + DeserializeOwned + Clone + Lerp<f32>> Synchronized<T> {
    pub fn new(options: SynchronizationOptions) -> Self {
        Self {
            options,
            owner: None,
            playback: Playback::default(),
        }
    }

    /// Sends the value `getter` returns to the other peers with the next network
    /// tick if this peer owns the object. Otherwise returns what its owner sent,
    /// once anything came. Only the last value before a tick leaves, so one that
    /// is there for a moment only must stay in it until then.
    pub fn update<F: FnOnce(&mut ComponentEventContext) -> T>(
        &mut self,
        ctx: &mut ComponentEventContext,
        resources: &mut Resources,
        getter: F,
    ) -> Option<T> {
        let value = getter(ctx);
        self.update_owner(ctx, resources, &value);
        let Resources { network, time, .. } = resources;
        if let Some((network_object_id, owner_id)) =
            ctx.scene.entry(ctx.game_object).and_then(|entry| {
                entry
                    .get_component::<ComponentNetworkObject>()
                    .ok()
                    .map(|c_netobj| (c_netobj.id, c_netobj.owner_id))
            })
        {
            // What an earlier owner sent is old by now, and has another clock.
            let before = self.owner.replace(owner_id);
            if before.is_some_and(|before| before != owner_id) {
                self.playback.start_anew();
            }
            let route = MessageRoute {
                network_object_id,
                component_uuid: self.options.component_uuid,
            };
            network.queue.receive_messages(
                Some(route),
                &mut SyncContext {
                    component: ctx,
                    time,
                },
                self,
            );
        }
        // After the messages, so an object that was just spawned shows what
        // came with it.
        self.update_remote(ctx, resources)
    }

    fn update_owner(
        &mut self,
        ctx: &mut ComponentEventContext,
        resources: &mut Resources,
        value: &T,
    ) {
        let Resources { network, time, .. } = resources;
        if !network.owns(ctx.scene, ctx.game_object) {
            return;
        }
        let Some(entry) = ctx.scene.entry(ctx.game_object) else {
            return;
        };
        let Some(c_netobj_id) = entry
            .get_component::<ComponentNetworkObject>()
            .ok()
            .map(|c_netobj| c_netobj.id)
        else {
            return;
        };
        if network.local_id.is_none() {
            return;
        }
        let Ok(data) = bincode::serde::encode_to_vec(value, bincode::config::standard()) else {
            return;
        };
        if let Some(server) = &mut network.server {
            // The host's own payload, kept for clients that join later.
            server
                .record_mut()
                .component_sync(c_netobj_id, self.options.component_uuid, &data);
        }
        let route = MessageRoute {
            network_object_id: c_netobj_id,
            component_uuid: self.options.component_uuid,
        };
        // The clock that the session does not set, so its syncs are even.
        network.syncs.put(route, time.static_time(), data);
    }

    /// Forgets what the owner sent, as if nothing had come yet.
    pub fn start_anew(&mut self) {
        self.playback.start_anew();
    }

    /// How often what the owner sent was timed anew, as it suddenly took another
    /// time to get here.
    pub fn restarts(&self) -> u32 {
        self.playback.restarts()
    }

    /// How old what the owner sent was when it was last shown, in seconds, without the
    /// time that the fastest syncs take to get here. `None` until one came.
    pub fn behind(&self) -> Option<f32> {
        self.playback.behind().map(|behind| behind as f32)
    }

    fn update_remote(
        &mut self,
        ctx: &mut ComponentEventContext,
        resources: &mut Resources,
    ) -> Option<T> {
        let Resources { network, time, .. } = resources;
        if network.owns(ctx.scene, ctx.game_object) {
            return None;
        }
        let delay = TICKS_BEHIND * f64::from(network.tick_period());
        self.playback
            .value(time.static_time(), delay, self.options.interpolate)
    }
}

/// What [`Synchronized`] reads while it takes in its component's syncs.
pub(crate) struct SyncContext<'a, 'b> {
    /// The synchronized component's object and scene.
    component: &'a mut ComponentEventContext<'b>,
    /// This peer's clock.
    time: &'a Time,
}

impl<T: Serialize + DeserializeOwned + Clone + Lerp<f32>> MessageHandler<SyncContext<'_, '_>>
    for Synchronized<T>
{
    fn handle_message(
        &mut self,
        context: &mut SyncContext,
        sender: MessageSender,
        message: &GameMessage,
    ) -> MessageHandlerResult {
        let SyncContext {
            component: ComponentEventContext {
                scene, game_object, ..
            },
            time,
        } = context;
        let Some(entry) = scene.entry(*game_object) else {
            return MessageHandlerResult::Ignore;
        };
        let Some((c_netobj_id, c_netobj_owner_id)) = entry
            .get_component::<ComponentNetworkObject>()
            .ok()
            .map(|c_netobj| (c_netobj.id, c_netobj.owner_id))
        else {
            return MessageHandlerResult::Ignore;
        };
        match message {
            GameMessage::SyncComponent {
                time: sync_time,
                from_client_id,
                network_object_id,
                component_uuid,
                data,
            } if c_netobj_id == *network_object_id
                && c_netobj_owner_id == sender.acting_client(*from_client_id)
                && *component_uuid == self.options.component_uuid =>
            {
                if let Ok((value, _)) =
                    bincode::serde::decode_from_slice(data, bincode::config::standard())
                {
                    self.playback.receive(*sync_time, time.static_time(), value);
                }
                MessageHandlerResult::Consume
            }
            // The latest payload a joining client receives in its snapshot. A
            // live sync that arrived first is newer.
            GameMessage::SnapshotComponent {
                network_object_id,
                component_uuid,
                data,
            } if sender == MessageSender::Server
                && c_netobj_id == *network_object_id
                && *component_uuid == self.options.component_uuid =>
            {
                if let Ok((value, _)) =
                    bincode::serde::decode_from_slice(data, bincode::config::standard())
                {
                    self.playback.seed(value);
                }
                MessageHandlerResult::Consume
            }
            _ => MessageHandlerResult::Ignore,
        }
    }
}
