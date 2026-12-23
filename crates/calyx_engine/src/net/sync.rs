use crate::component::ComponentEventContext;
use crate::core::Time;
use crate::net::{
    ComponentNetworkObject, GameMessage, MessageHandler, MessageHandlerResult, MessageRoute,
    MessageSender,
};
use crate::resource::Resources;
use lerp::Lerp;
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::collections::BTreeMap;
use typed_builder::TypedBuilder;
use uuid::Uuid;

#[derive(Clone, TypedBuilder)]
pub struct SynchronizationOptions {
    #[builder(default = true)]
    pub interpolate: bool,
    pub component_uuid: Uuid,
    #[builder(default = 100)]
    pub max_ticks: u32,
}

#[derive(Clone)]
pub struct Synchronized<T> {
    options: SynchronizationOptions,
    history: BTreeMap<u32, T>,
}

impl<T: Serialize + DeserializeOwned + Clone + Lerp<f32>> Synchronized<T> {
    pub fn new(options: SynchronizationOptions) -> Self {
        Self {
            options,
            history: Default::default(),
        }
    }

    fn prune(&mut self, target_tick: u32) {
        let keep_from = target_tick.saturating_sub(self.options.max_ticks);
        self.history.retain(|&tick, _| tick >= keep_from);
    }

    pub fn value(&self, time: &Time, network_tick_period: f32) -> Option<T> {
        let target_time = (time.time() - 3.0 * f64::from(network_tick_period)).max(0.0);
        let render_tick = time.time_to_tick(target_time);
        let before = self.history.range(..=render_tick).next_back();
        let after = self.history.range(render_tick..).next();
        if !self.options.interpolate {
            return before.map(|(_, value)| value.clone());
        }
        match (before, after) {
            (Some((&tick_a, a)), Some((&tick_b, b))) if tick_a != tick_b => {
                let alpha =
                    ((render_tick - tick_a) as f32 / (tick_b - tick_a) as f32).clamp(0.0, 1.0);
                Some(a.clone().lerp(b.clone(), alpha))
            }
            (Some((_, a)), _) => Some(a.clone()),
            _ => None,
        }
    }

    pub fn update<F: FnOnce(&mut ComponentEventContext) -> T>(
        &mut self,
        ctx: &mut ComponentEventContext,
        resources: &mut Resources,
        getter: F,
    ) -> Option<T> {
        let value = getter(ctx);
        self.update_owner(ctx, resources, &value);
        let new_value = self.update_remote(ctx, resources);
        let Resources { network, time, .. } = resources;
        if let Some(network_object_id) = ctx.scene.entry(ctx.game_object).and_then(|entry| {
            entry
                .get_component::<ComponentNetworkObject>()
                .ok()
                .map(|c_netobj| c_netobj.id)
        }) {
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
        self.prune(time.current_tick());
        new_value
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
        let Some(self_client_id) = network.local_id else {
            return;
        };
        let Ok(data) = bincode::serde::encode_to_vec(value, bincode::config::standard()) else {
            return;
        };
        if let Some(server) = &mut network.server {
            // The host's own payload, kept for clients that join later.
            server
                .record_mut()
                .component_sync(c_netobj_id, self.options.component_uuid, &data);
        }
        let message = GameMessage::SyncComponent {
            time: time.time(),
            from_client_id: self_client_id,
            network_object_id: c_netobj_id,
            component_uuid: self.options.component_uuid,
            data,
        };
        if let Some(server) = &mut network.server {
            if let Err(e) = server.broadcast_message_except(self_client_id, &message) {
                log::warn!("Failed to broadcast SyncComponent: {e}");
            }
        } else if let Err(e) = network.client.send_message(&message) {
            log::warn!("Failed to send SyncComponent: {e}");
        }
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
        self.value(time, network.tick_period())
    }
}

/// What [`Synchronized`] reads while it takes in its component's syncs.
pub(crate) struct SyncContext<'a, 'b> {
    /// The synchronized component's object and scene.
    component: &'a mut ComponentEventContext<'b>,
    /// Clock the syncs' time stamps are placed on.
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
                    self.history.insert(time.time_to_tick(*sync_time), value);
                }
                MessageHandlerResult::Consume
            }
            // The latest payload a joining client receives in its snapshot.
            // It only seeds an empty history: a live sync that arrived first
            // is newer. It is placed at the current tick, since its owner's
            // time stamp predates this client's clock sync.
            GameMessage::SnapshotComponent {
                network_object_id,
                component_uuid,
                data,
            } if sender == MessageSender::Server
                && c_netobj_id == *network_object_id
                && *component_uuid == self.options.component_uuid =>
            {
                if self.history.is_empty() {
                    if let Ok((value, _)) =
                        bincode::serde::decode_from_slice(data, bincode::config::standard())
                    {
                        self.history.insert(time.current_tick(), value);
                    }
                }
                MessageHandlerResult::Consume
            }
            _ => MessageHandlerResult::Ignore,
        }
    }
}
