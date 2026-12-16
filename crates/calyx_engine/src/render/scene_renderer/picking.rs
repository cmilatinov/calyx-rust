use crate::assets::texture::Texture;
use crate::render::draw_collection::{register_object_id, DrawCollection};
use crate::render::RenderContext;
use egui_wgpu::wgpu;
use std::collections::HashMap;
use std::sync::{mpsc, Arc};
use uuid::Uuid;

struct PendingObjectIdReadback {
    receiver: mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    object_ids: Arc<[Uuid]>,
    pixel: (u32, u32),
}

#[derive(Clone, Copy)]
struct CompletedObjectPick {
    pixel: (u32, u32),
    game_object: Option<Uuid>,
}

/// Which game object each object id of a view's object id pass stands for,
/// and the readbacks that turn a pixel of that pass into a game object.
///
/// Object ids start at 1, the index of their game object in the frame's ids
/// plus one; 0 is a pixel nothing was drawn on.
pub(super) struct ObjectPicker {
    readback: wgpu::Buffer,
    /// The game object of each object id the last finished frame drew.
    pub(super) object_ids: Arc<[Uuid]>,
    /// The game objects of the frame being prepared, in object id order.
    pub(super) object_ids_build: Vec<Uuid>,
    /// The object id of each game object of the frame being prepared.
    pub(super) object_id_lookup: HashMap<Uuid, u32>,
    pending: Option<PendingObjectIdReadback>,
    completed: Option<CompletedObjectPick>,
}

impl ObjectPicker {
    /// A picker with no object ids, reading back through a buffer of its own.
    pub(super) fn new(device: &wgpu::Device) -> Self {
        Self {
            readback: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("scene_object_id_readback"),
                size: 256,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
            object_ids: Default::default(),
            object_ids_build: Default::default(),
            object_id_lookup: Default::default(),
            pending: None,
            completed: None,
        }
    }

    /// Starts the frame's object ids from those `draws` gave their objects.
    pub(super) fn begin_frame(&mut self, draws: &DrawCollection) {
        self.object_ids_build.clone_from(&draws.object_ids);
        self.object_id_lookup.clone_from(&draws.object_id_lookup);
    }

    /// The object id of `game_object_id` this frame, giving it one when it
    /// has none yet, as a gizmo drawn for an object without a mesh needs.
    pub(super) fn register(&mut self, game_object_id: Uuid) -> u32 {
        register_object_id(
            &mut self.object_id_lookup,
            &mut self.object_ids_build,
            game_object_id,
        )
    }

    /// Makes the frame's object ids the ones picks read.
    pub(super) fn finish_object_ids(&mut self) {
        self.object_ids = Arc::from(std::mem::take(&mut self.object_ids_build));
    }

    /// The object id `game_object_id` was drawn with, or 0 for none.
    pub(super) fn object_id_for_game_object(&self, game_object_id: Option<Uuid>) -> u32 {
        let Some(game_object_id) = game_object_id else {
            return 0;
        };
        self.object_id_lookup
            .get(&game_object_id)
            .copied()
            .unwrap_or_default()
    }

    /// Requests a readback of `object_id_texture` at pixel `(x, y)`, inside
    /// it, and returns the latest completed value while keeping one readback
    /// in flight.
    pub(super) fn request_pick(
        &mut self,
        render_context: &RenderContext,
        object_id_texture: &Texture,
        x: u32,
        y: u32,
    ) -> Option<Uuid> {
        if self.pending.is_none() {
            self.submit(render_context, object_id_texture, x, y);
        }

        self.completed
            .and_then(|CompletedObjectPick { game_object, .. }| game_object)
    }

    /// Reads back `object_id_texture` at pixel `(x, y)`, inside it, and
    /// waits for the game object drawn there.
    pub(super) fn pick(
        &mut self,
        render_context: &RenderContext,
        object_id_texture: &Texture,
        x: u32,
        y: u32,
    ) -> Option<Uuid> {
        self.finish_pending(render_context, true);
        self.submit(render_context, object_id_texture, x, y);
        self.finish_pending(render_context, true);

        match self.completed {
            Some(CompletedObjectPick { pixel, game_object }) if pixel == (x, y) => game_object,
            _ => None,
        }
    }

    fn submit(
        &mut self,
        render_context: &RenderContext,
        object_id_texture: &Texture,
        x: u32,
        y: u32,
    ) {
        let device = render_context.device();
        let queue = render_context.queue();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("scene_object_id_readback"),
        });

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &object_id_texture.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(Some(encoder.finish()));

        let slice = self.readback.slice(..4);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });

        self.pending = Some(PendingObjectIdReadback {
            receiver: rx,
            object_ids: Arc::clone(&self.object_ids),
            pixel: (x, y),
        });
    }

    /// Drops the readback in flight and the last completed pick, as a resize
    /// of the object id texture makes them stale.
    pub(super) fn cancel_pending(&mut self) {
        if self.pending.take().is_some() {
            self.readback.unmap();
        }
        self.completed = None;
    }

    /// Takes the result of the readback in flight once it completes, waiting
    /// for it when `wait` is set.
    pub(super) fn finish_pending(&mut self, render_context: &RenderContext, wait: bool) {
        let device = render_context.device();
        loop {
            let Some(pending) = self.pending.as_ref() else {
                return;
            };

            let _ = device.poll(wgpu::Maintain::Poll);
            match pending.receiver.try_recv() {
                Ok(Ok(())) => break,
                Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => {
                    log::warn!("Object id readback failed or disconnected");
                    self.pending = None;
                    self.completed = None;
                    return;
                }
                Err(mpsc::TryRecvError::Empty) if wait => continue,
                Err(mpsc::TryRecvError::Empty) => return,
            }
        }

        let pending = self.pending.take().unwrap();
        let slice = self.readback.slice(..4);
        let data = slice.get_mapped_range();
        let object_id = data
            .get(..size_of::<u32>())
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_ne_bytes)
            .unwrap_or_default();
        drop(data);
        self.readback.unmap();

        self.completed = Some(CompletedObjectPick {
            pixel: pending.pixel,
            game_object: if object_id == 0 {
                None
            } else {
                pending.object_ids.get((object_id - 1) as usize).copied()
            },
        });
    }
}
