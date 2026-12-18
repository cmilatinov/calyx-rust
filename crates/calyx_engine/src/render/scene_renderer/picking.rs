use crate::render::draw_collection::{DrawCollection, ObjectIds};
use crate::render::RenderContext;
use crate::render::RenderTarget;
use egui_wgpu::wgpu;
use std::collections::HashMap;
use std::sync::{mpsc, Arc};
use uuid::Uuid;

struct PendingObjectIdReadback {
    receiver: mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    /// The frame's object ids when the readback was submitted.
    object_ids: Arc<Vec<Uuid>>,
    own_ids: Vec<Uuid>,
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
/// The view shares the object ids of the draw collection it drew and adds
/// its own after them for the objects only its gizmos draw. Object ids start
/// at 1; 0 is a pixel nothing was drawn on.
pub(super) struct ObjectPicker {
    readback: wgpu::Buffer,
    /// The draw collection's object ids of the last frame.
    object_ids: Arc<Vec<Uuid>>,
    /// The objects only the view's gizmos drew, numbered after `object_ids`.
    own_ids: Vec<Uuid>,
    own_lookup: HashMap<Uuid, u32>,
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
            own_ids: Default::default(),
            own_lookup: Default::default(),
            pending: None,
            completed: None,
        }
    }

    /// Starts the frame with the object ids `draws` gave their objects.
    pub(super) fn begin_frame(&mut self, draws: &DrawCollection) {
        self.object_ids = Arc::clone(draws.object_ids.ids());
        self.own_ids.clear();
        self.own_lookup.clear();
    }

    /// The object id of `game_object_id` this frame: the one `draws` gave
    /// it, or one of the view's own, as a gizmo drawn for an object without
    /// a mesh needs.
    pub(super) fn register(&mut self, draws: &ObjectIds, game_object_id: Uuid) -> u32 {
        if let Some(object_id) = draws.get(game_object_id) {
            return object_id;
        }
        let first = self.object_ids.len() as u32;
        let own_ids = &mut self.own_ids;
        *self.own_lookup.entry(game_object_id).or_insert_with(|| {
            own_ids.push(game_object_id);
            first + own_ids.len() as u32
        })
    }

    /// How many object ids the last frame gave out.
    #[cfg(test)]
    pub(super) fn object_count(&self) -> usize {
        self.object_ids.len() + self.own_ids.len()
    }

    /// The object id `game_object_id` was drawn with, or 0 for none.
    pub(super) fn object_id_for_game_object(&self, game_object_id: Option<Uuid>) -> u32 {
        let Some(game_object_id) = game_object_id else {
            return 0;
        };
        if let Some(object_id) = self.own_lookup.get(&game_object_id) {
            return *object_id;
        }
        self.object_ids
            .iter()
            .position(|id| *id == game_object_id)
            .map_or(0, |index| index as u32 + 1)
    }

    /// Requests a readback of `object_id_texture` at pixel `(x, y)`, inside
    /// it, and returns the latest completed value while keeping one readback
    /// in flight.
    pub(super) fn request_pick(
        &mut self,
        render_context: &RenderContext,
        object_id_texture: &RenderTarget,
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
        object_id_texture: &RenderTarget,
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
        object_id_texture: &RenderTarget,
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
            own_ids: self.own_ids.clone(),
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
            game_object: (object_id as usize).checked_sub(1).and_then(|index| {
                let own = index.checked_sub(pending.object_ids.len());
                match own {
                    None => pending.object_ids.get(index),
                    Some(own) => pending.own_ids.get(own),
                }
                .copied()
            }),
        });
    }
}
